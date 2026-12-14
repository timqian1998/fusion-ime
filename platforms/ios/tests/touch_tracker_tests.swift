import CoreGraphics
import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class TouchTrackerTests: XCTestCase {
    private typealias Tracker = TouchTracker<Int>

    private struct Surface {
        var tracker = Tracker()
        let layout: KeyboardLayout

        init(panel: KeyboardPanel = .letters) {
            var state = KeyState()
            if panel != .letters { _ = state.tap(.numbers, at: 0) }
            if panel == .symbols { _ = state.tap(.more, at: 0) }
            layout = KeyboardLayout(size: CGSize(width: 402, height: 263), state: state, english: false,
                                    globe: true, returnTitle: "", comma: "，")
        }

        func point(_ key: KeyboardKey) -> CGPoint {
            let cap = layout.keys.first { $0.key == key }!.cap
            return CGPoint(x: cap.midX, y: cap.midY)
        }

        mutating func send(_ phase: Tracker.Phase, _ id: Int, _ key: KeyboardKey, _ time: TimeInterval) -> [Tracker.Effect] {
            let location = point(key)
            return tracker.handle(phase, id: id, point: location, time: time, layout: layout)
        }

        mutating func fire(_ id: Int, _ time: TimeInterval, english: Bool = false,
                           cursor: Bool = false) -> [Tracker.Effect] {
            tracker.fireTimer(for: id, at: time, layout: layout, englishPunctuation: english, canStartCursor: cursor)
        }
    }

    func testLetterPopupTracksSlidingAndReleaseUsesFinalLocation() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .letter("g"), 0), [])
        XCTAssertEqual(surface.tracker.pressed, .letter("g"))
        XCTAssertEqual(surface.send(.moved, 0, .letter("h"), 0.03), [])
        XCTAssertEqual(surface.tracker.pressed, .letter("h"))
        XCTAssertEqual(surface.send(.ended, 0, .letter("j"), 0.05), [.key(.letter("j"), at: 0.05, repeating: false)])
        XCTAssertNil(surface.tracker.pressed)
    }

    func testDigitsAndSymbolsSlideAndRollOver() {
        for (panel, first, next) in [(KeyboardPanel.numbers, KeyboardKey.digit("1"), KeyboardKey.digit("2")),
                                     (.symbols, .symbol("["), .symbol("]"))] {
            var surface = Surface(panel: panel)
            XCTAssertEqual(surface.send(.began, 0, first, 0), [])
            XCTAssertEqual(surface.send(.moved, 0, next, 0.01), [])
            XCTAssertEqual(surface.tracker.pressed, next)
            XCTAssertEqual(surface.send(.began, 1, first, 0.02), [.key(next, at: 0.02, repeating: false)])
            XCTAssertEqual(surface.send(.ended, 1, first, 0.03), [.key(first, at: 0.03, repeating: false)])
            XCTAssertEqual(surface.send(.ended, 0, next, 0.04), [])
        }
    }

    func testLetterSlideIntoCandidateBarDoesNotTypeOrExpand() throws {
        var surface = Surface()
        let bar = BarLayout(width: 402, hasCandidates: true, overlay: .keys)
        let button = try XCTUnwrap(bar.expand)
        let point = CGPoint(x: button.rect.midX, y: button.rect.midY)
        _ = surface.send(.began, 0, .letter("p"), 0)
        XCTAssertEqual(surface.tracker.handle(.moved, id: 0, point: point, time: 0.01, layout: surface.layout, bar: bar), [])
        XCTAssertNil(surface.tracker.pressed)
        XCTAssertEqual(surface.tracker.handle(.ended, id: 0, point: point, time: 0.02, layout: surface.layout, bar: bar), [])
    }

    func testSlidingAcrossFunctionKeysDoesNotActivateThem() {
        var surface = Surface()
        for function in [KeyboardKey.shift, .backspace, .numbers, .english, .space, .enter, .comma] {
            _ = surface.send(.began, 0, .letter("a"), 0)
            XCTAssertEqual(surface.send(.moved, 0, function, 0.01), [])
            XCTAssertNil(surface.tracker.pressed)
            XCTAssertEqual(surface.send(.ended, 0, function, 0.02), [])

            _ = surface.send(.began, 1, function, 0.03)
            _ = surface.send(.moved, 1, .letter("a"), 0.04)
            XCTAssertNil(surface.tracker.pressed)
            XCTAssertEqual(surface.send(.ended, 1, .letter("a"), 0.05), [])
        }
        _ = surface.send(.began, 0, .space, 0.1)
        _ = surface.send(.moved, 0, .letter("a"), 0.11)
        XCTAssertEqual(surface.send(.ended, 0, .space, 0.12), [.key(.space, at: 0.12, repeating: false)])
    }

    func testNihaoOverlappingTapsCommitOnTheNextDown() {
        var surface = Surface()
        let keys = "nihao".unicodeScalars.map(KeyboardKey.letter)
        XCTAssertEqual(surface.send(.began, 0, keys[0], 0), [])
        for index in keys.indices.dropFirst() {
            let time = Double(index) * 0.03
            XCTAssertEqual(surface.send(.began, index, keys[index], time), [.key(keys[index - 1], at: time, repeating: false)])
            XCTAssertEqual(surface.send(.ended, index - 1, keys[index - 1], time + 0.01), [])
            XCTAssertEqual(surface.tracker.pressed, keys[index])
        }
        XCTAssertEqual(surface.send(.ended, 4, keys[4], 0.15), [.key(keys[4], at: 0.15, repeating: false)])
    }

    func testSameKeyWithReversedLiftOrderProducesBothTaps() {
        var surface = Surface()
        let key = KeyboardKey.letter("i")
        _ = surface.send(.began, 0, key, 0)
        XCTAssertEqual(surface.send(.began, 1, key, 0.01), [.key(key, at: 0.01, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 1, key, 0.02), [.key(key, at: 0.02, repeating: false)])
        XCTAssertEqual(surface.send(.moved, 0, .letter("o"), 0.03), [])
        XCTAssertNil(surface.tracker.pressed)
        XCTAssertEqual(surface.send(.ended, 0, .letter("o"), 0.04), [])
    }

    func testFunctionalOverlapPreservesReleaseAndFlushesEarlierPrintable() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .shift, 0), [.key(.shift, at: 0, repeating: false)])
        XCTAssertEqual(surface.send(.began, 1, .letter("a"), 0.01), [])
        XCTAssertEqual(surface.send(.ended, 1, .letter("a"), 0.02),
                       [.key(.letter("a"), at: 0.02, repeating: false, heldShift: true)])
        XCTAssertEqual(surface.send(.ended, 0, .shift, 0.03), [.releaseHeldShift(pressedAt: 0)])

        _ = surface.send(.began, 0, .letter("h"), 0.1)
        XCTAssertEqual(surface.send(.began, 1, .space, 0.11), [.key(.letter("h"), at: 0.11, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 1, .space, 0.12), [.key(.space, at: 0.12, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .letter("h"), 0.13), [])
    }

    func testSpaceThenLetterWithReversedLiftOrderTypesWoMen() {
        var surface = Surface()
        var output: [Tracker.Effect] = []
        for (id, letter, time) in [(0, KeyboardKey.letter("w"), 0.0), (1, .letter("o"), 0.02)] {
            output += surface.send(.began, id, letter, time)
            output += surface.send(.ended, id, letter, time + 0.01)
        }
        output += surface.send(.began, 2, .space, 0.04)
        output += surface.send(.began, 3, .letter("m"), 0.05)
        output += surface.send(.ended, 3, .letter("m"), 0.06)
        output += surface.send(.ended, 2, .space, 0.07)
        output += surface.send(.began, 4, .letter("e"), 0.08)
        output += surface.send(.ended, 4, .letter("e"), 0.09)
        output += surface.send(.began, 5, .letter("n"), 0.10)
        output += surface.send(.ended, 5, .letter("n"), 0.11)
        XCTAssertEqual(output, [
            .key(.letter("w"), at: 0.01, repeating: false), .key(.letter("o"), at: 0.03, repeating: false),
            .scheduleTimer(2, after: 0.35), .cancelTimer(2),
            .key(.space, at: 0.05, repeating: false), .key(.letter("m"), at: 0.06, repeating: false),
            .key(.letter("e"), at: 0.09, repeating: false), .key(.letter("n"), at: 0.11, repeating: false),
        ])
    }

    func testOverlappingSpaceTapsBothTypeOnce() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .space, 0), [.scheduleTimer(0, after: 0.35)])
        XCTAssertEqual(surface.send(.began, 1, .space, 0.01), [.cancelTimer(0), .key(.space, at: 0.01, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 1, .space, 0.02), [.key(.space, at: 0.02, repeating: false)])
        XCTAssertEqual(surface.send(.moved, 0, .space, 0.03), [])
        XCTAssertNil(surface.tracker.pressed)
        XCTAssertEqual(surface.send(.ended, 0, .space, 0.04), [])
    }

    func testLetterSpaceLetterCommitInDownOrder() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .letter("o"), 0), [])
        XCTAssertEqual(surface.send(.began, 1, .space, 0.01), [.key(.letter("o"), at: 0.01, repeating: false)])
        XCTAssertEqual(surface.send(.began, 2, .letter("m"), 0.02), [.key(.space, at: 0.02, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 2, .letter("m"), 0.03), [.key(.letter("m"), at: 0.03, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 1, .space, 0.04), [])
        XCTAssertEqual(surface.send(.ended, 0, .letter("o"), 0.05), [])
    }

    func testShortCommaOverlapCancelsLongPressAndTypesBeforeLetter() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .comma, 0), [.scheduleTimer(0, after: 0.38)])
        XCTAssertEqual(surface.send(.began, 1, .letter("m"), 0.37),
                       [.cancelTimer(0), .key(.comma, at: 0.37, repeating: false)])
        XCTAssertFalse(surface.tracker.needsTimer(for: 0))
        XCTAssertEqual(surface.fire(0, 0.38), [])
        XCTAssertTrue(surface.tracker.choices.isEmpty)
        XCTAssertEqual(surface.send(.ended, 1, .letter("m"), 0.39), [.key(.letter("m"), at: 0.39, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .comma, 0.40), [])
    }

    func testAnotherFingerDoesNotTypeWhileCommaMenuIsOpen() {
        var surface = Surface()
        _ = surface.send(.began, 0, .comma, 0)
        XCTAssertEqual(surface.fire(0, 0.38), [])
        XCTAssertFalse(surface.tracker.choices.isEmpty)
        XCTAssertEqual(surface.send(.began, 1, .letter("m"), 0.39), [])
        XCTAssertEqual(surface.send(.ended, 0, .comma, 0.40), [])
        XCTAssertEqual(surface.send(.ended, 1, .letter("m"), 0.41), [])
        XCTAssertFalse(surface.tracker.choices.isEmpty)
    }

    func testSpaceAndCommaCommitBeforeEveryKeyAcrossPanels() {
        for panel in [KeyboardPanel.letters, .numbers, .symbols] {
            let layout = Surface(panel: panel).layout
            for key in layout.keys.map(\.key) {
                for first in [KeyboardKey.space, .comma] {
                    var surface = Surface(panel: panel)
                    _ = surface.send(.began, 0, first, 0)
                    let effects = surface.send(.began, 1, key, 0.01)
                    var expected: [Tracker.Effect] = [.cancelTimer(0), .key(first, at: 0.01, repeating: false)]
                    if key == .comma { expected.append(.scheduleTimer(1, after: 0.38)) }
                    if key == .backspace { expected.append(.scheduleTimer(1, after: DeleteRepeat.delay)) }
                    if [KeyboardKey.backspace, .shift, .numbers, .more, .alphabet].contains(key) {
                        expected.append(.key(key, at: 0.01, repeating: false))
                    }
                    XCTAssertEqual(effects, expected, "\(first) before \(key)")
                    XCTAssertEqual(surface.send(.ended, 0, first, 0.02), [])
                }
            }
        }
    }

    func testNativeGlobeDownCommitsSpaceAndShortComma() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .space, 0), [.scheduleTimer(0, after: 0.35)])
        XCTAssertEqual(surface.tracker.globeBegan(at: 0.01), [.cancelTimer(0), .key(.space, at: 0.01, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .space, 0.02), [])

        _ = surface.send(.began, 1, .comma, 0.03)
        XCTAssertEqual(surface.tracker.globeBegan(at: 0.04), [.cancelTimer(1), .key(.comma, at: 0.04, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 1, .comma, 0.05), [])
    }

    func testSpaceAndCommaCanSlideBackForATapAfterLeavingBeforeOverlap() {
        for key in [KeyboardKey.space, .comma] {
            var surface = Surface()
            _ = surface.send(.began, 0, key, 0)
            XCTAssertEqual(surface.send(.moved, 0, .letter("a"), 0.01), [.cancelTimer(0)])
            XCTAssertEqual(surface.send(.began, 1, .letter("b"), 0.02), [])
            XCTAssertEqual(surface.send(.ended, 1, .letter("b"), 0.03), [.key(.letter("b"), at: 0.03, repeating: false)])
            XCTAssertEqual(surface.send(.moved, 0, key, 0.04), [])
            XCTAssertEqual(surface.send(.ended, 0, key, 0.05), [.key(key, at: 0.05, repeating: false)])
        }
    }

    func testHeldShiftCapitalizesAnOverlappingLetterWithoutArmingTheNextTap() {
        var surface = Surface()
        var state = KeyState()
        let shift = surface.send(.began, 0, .shift, 0)
        XCTAssertEqual(shift, [.key(.shift, at: 0, repeating: false)])
        XCTAssertEqual(surface.send(.began, 1, .letter("a"), 0.01), [])
        let capital = surface.send(.began, 2, .space, 0.02)
        let release = surface.send(.ended, 0, .shift, 0.03)
        XCTAssertEqual(release, [.releaseHeldShift(pressedAt: 0)])
        XCTAssertEqual(surface.send(.ended, 1, .letter("a"), 0.04), [])
        let space = surface.send(.ended, 2, .space, 0.05)
        _ = surface.send(.began, 3, .letter("b"), 0.06)
        let lower = surface.send(.ended, 3, .letter("b"), 0.07)
        let output = (shift + capital + release + space + lower).compactMap { effect -> InputAction? in
            if case let .releaseHeldShift(time) = effect { state.releaseHeldShift(pressedAt: time) }
            guard case let .key(key, time, repeating, heldShift) = effect else { return nil }
            return state.tap(key, at: time, repeating: repeating, heldShift: heldShift)
        }
        XCTAssertEqual(output, [.key(Key(character: "A", modifiers: .shift), 0.02), .key(Key(character: " "), 0.05),
                                .key(Key(character: "b"), 0.07)])
    }

    func testBackspaceCommitsOnDownAndEnterStillWaitsForReleaseDuringOverlap() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .backspace, 0),
                       [.scheduleTimer(0, after: DeleteRepeat.delay), .key(.backspace, at: 0, repeating: false)])
        XCTAssertEqual(surface.send(.began, 1, .letter("a"), 0.01), [])
        XCTAssertTrue(surface.tracker.needsTimer(for: 0))
        XCTAssertEqual(surface.send(.ended, 1, .letter("a"), 0.02), [.key(.letter("a"), at: 0.02, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .backspace, 0.03), [.cancelTimer(0)])

        XCTAssertEqual(surface.send(.began, 0, .enter, 0.04), [])
        XCTAssertEqual(surface.send(.began, 1, .letter("b"), 0.05), [])
        XCTAssertEqual(surface.send(.ended, 1, .letter("b"), 0.06), [.key(.letter("b"), at: 0.06, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .enter, 0.07), [.key(.enter, at: 0.07, repeating: false)])
    }

    func testBackspaceRepeatsAndLiftingDoesNotSendAnotherDelete() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .backspace, 0),
                       [.scheduleTimer(0, after: DeleteRepeat.delay), .key(.backspace, at: 0, repeating: false)])
        var time = DeleteRepeat.delay
        for count in 1...14 {
            let interval = DeleteRepeat.interval(after: count)
            XCTAssertEqual(surface.fire(0, time), [.key(.backspace, at: time, repeating: true),
                                                   .scheduleTimer(0, after: interval)])
            time += interval
        }
        XCTAssertEqual(surface.send(.ended, 0, .backspace, 2), [.cancelTimer(0)])
        XCTAssertEqual(surface.fire(0, 2.1), [])
    }

    func testHoldCancelsWhenLeavingAndDoesNotRearmOnReturn() {
        var surface = Surface()
        for key in [KeyboardKey.backspace, .comma] {
            _ = surface.send(.began, 0, key, 0)
            XCTAssertEqual(surface.send(.moved, 0, .letter("a"), 0.1), [.cancelTimer(0)])
            XCTAssertEqual(surface.send(.moved, 0, key, 0.2), [])
            XCTAssertEqual(surface.fire(0, 0.5), [])
            XCTAssertEqual(surface.send(.ended, 0, key, 0.6), key == .backspace ? [] : [.key(key, at: 0.6, repeating: false)])
        }
        _ = surface.send(.began, 0, .backspace, 1)
        _ = surface.fire(0, 1.42)
        XCTAssertEqual(surface.send(.moved, 0, .letter("a"), 1.5), [.cancelTimer(0)])
        XCTAssertEqual(surface.send(.ended, 0, .backspace, 1.6), [])
    }

    func testCommaLongPressAllowsDragToAChoice() throws {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .comma, 0), [.scheduleTimer(0, after: 0.38)])
        XCTAssertEqual(surface.fire(0, 0.38), [])
        let choice = try XCTUnwrap(surface.tracker.choices.first)
        let point = CGPoint(x: choice.hit.midX, y: choice.hit.midY)
        XCTAssertEqual(surface.tracker.handle(.moved, id: 0, point: point, time: 0.4, layout: surface.layout), [])
        XCTAssertEqual(surface.tracker.selected, .symbol("。"))
        XCTAssertEqual(surface.tracker.handle(.ended, id: 0, point: point, time: 0.45, layout: surface.layout),
                       [.key(.symbol("。"), at: 0.45, repeating: false)])
        XCTAssertTrue(surface.tracker.choices.isEmpty)
    }

    func testCommaMenuCanBeTappedAfterReleaseOrDismissedOutside() throws {
        var surface = Surface()
        _ = surface.send(.began, 0, .comma, 0)
        _ = surface.fire(0, 0.38, english: true)
        XCTAssertEqual(surface.send(.ended, 0, .comma, 0.4), [])
        let choice = try XCTUnwrap(surface.tracker.choices.first)
        let point = CGPoint(x: choice.hit.midX, y: choice.hit.midY)
        XCTAssertEqual(surface.tracker.handle(.began, id: 1, point: point, time: 0.5, layout: surface.layout), [])
        XCTAssertEqual(surface.tracker.selected, .symbol("."))
        XCTAssertEqual(surface.tracker.handle(.ended, id: 1, point: point, time: 0.51, layout: surface.layout),
                       [.key(.symbol("."), at: 0.51, repeating: false)])
        XCTAssertTrue(surface.tracker.choices.isEmpty)

        _ = surface.send(.began, 0, .comma, 1)
        _ = surface.fire(0, 1.38)
        _ = surface.send(.ended, 0, .comma, 1.4)
        _ = surface.send(.began, 1, .letter("q"), 1.5)
        _ = surface.send(.began, 2, .letter("w"), 1.51)
        XCTAssertEqual(surface.send(.ended, 1, .letter("q"), 1.52), [])
        XCTAssertTrue(surface.tracker.choices.isEmpty)
        XCTAssertEqual(surface.send(.ended, 2, .letter("w"), 1.53), [])
    }

    func testCancelledTouchesAndResetClearPressesAndTimers() {
        var surface = Surface()
        _ = surface.send(.began, 0, .backspace, 0)
        XCTAssertEqual(surface.tracker.reset(), [.cancelTimer(0)])
        XCTAssertFalse(surface.tracker.needsTimer(for: 0))
        XCTAssertNil(surface.tracker.pressed)
        XCTAssertEqual(surface.send(.ended, 0, .backspace, 0.1), [])
        _ = surface.send(.began, 0, .comma, 1)
        _ = surface.fire(0, 1.38)
        XCTAssertEqual(surface.send(.cancelled, 0, .comma, 1.4), [])
        XCTAssertTrue(surface.tracker.choices.isEmpty)
        _ = surface.send(.began, 0, .letter("a"), 2)
        XCTAssertEqual(surface.send(.cancelled, 0, .letter("a"), 2.1), [])
        XCTAssertNil(surface.tracker.pressed)
        XCTAssertEqual(surface.send(.began, 1, .letter("b"), 2.2), [])
    }

    func testExpandCollapseAndEnabledFilterKeepTheirBarActions() throws {
        var tracker = Tracker()
        let layout = Surface().layout
        let panel = CandidatePanelLayout(area: layout.keyArea, selected: .auto, active: true, japanese: false, english: true)
        let compact = BarLayout(width: 402, hasCandidates: true, overlay: .keys)
        let expanded = BarLayout(width: 402, hasCandidates: true, overlay: .candidates)
        for (button, bar, showsKeys) in [(try XCTUnwrap(compact.expand), compact, true),
                                        (try XCTUnwrap(expanded.expand), expanded, false),
                                        (panel.filters[1], expanded, false), (panel.filters[2], expanded, false)] {
            let point = CGPoint(x: button.rect.midX, y: button.rect.midY)
            let keys = showsKeys ? layout : nil
            XCTAssertEqual(tracker.handle(.began, id: 0, point: point, time: 0, layout: keys, bar: bar, panel: panel), [])
            XCTAssertEqual(tracker.handle(.ended, id: 0, point: point, time: 0.01, layout: keys, bar: bar, panel: panel),
                           button.enabled ? [.bar(button.action)] : [])
        }
    }

    func testPublicSummaryCountsFinishedContactsInBatchesOf200() {
        var surface = Surface()
        for _ in 0..<196 {
            _ = surface.send(.began, 0, .letter("a"), 0)
            XCTAssertEqual(surface.send(.ended, 0, .letter("a"), 0.01).count, 1)
        }
        _ = surface.send(.began, 0, .letter("a"), 1)
        XCTAssertEqual(surface.send(.ended, 0, .space, 1.1), [])
        _ = surface.send(.began, 0, .letter("a"), 2)
        XCTAssertEqual(surface.send(.cancelled, 0, .letter("a"), 2.1), [])
        _ = surface.send(.began, 0, .comma, 3)
        _ = surface.fire(0, 3.38)
        XCTAssertEqual(surface.send(.ended, 0, .comma, 3.4), [])
        _ = surface.send(.began, 1, .letter("q"), 3.5)
        let effects = surface.send(.ended, 1, .letter("q"), 3.6)
        if case .summary(let report)? = effects.first {
            XCTAssertEqual(report.touches, 200)
            XCTAssertEqual(report.keys, 196)
            XCTAssertEqual(report.droppedOutside, 1)
            XCTAssertEqual(report.cancelled, 1)
            XCTAssertEqual(report.duringMenu, 2)
        } else {
            XCTFail("Expected the summary with the 200th completed contact")
        }
        _ = surface.send(.began, 0, .letter("a"), 4)
        XCTAssertEqual(surface.send(.ended, 0, .letter("a"), 4.01), [.key(.letter("a"), at: 4.01, repeating: false)])
    }

    func testPublicSummaryCountsEarlySpaceAndCommaExactlyOnce() {
        var surface = Surface()
        for _ in 0..<192 {
            _ = surface.send(.began, 0, .letter("a"), 0)
            _ = surface.send(.ended, 0, .letter("a"), 0.01)
        }
        for (first, start) in [(KeyboardKey.space, 1.0), (.comma, 2.0)] {
            _ = surface.send(.began, 0, first, start)
            _ = surface.send(.began, 1, .letter("b"), start + 0.01)
            _ = surface.send(.ended, 1, .letter("b"), start + 0.02)
            XCTAssertEqual(surface.send(.ended, 0, first, start + 0.03), [])
        }
        _ = surface.send(.began, 0, .space, 3)
        XCTAssertEqual(surface.send(.ended, 0, .letter("a"), 3.01), [.cancelTimer(0)])
        _ = surface.send(.began, 0, .space, 4)
        XCTAssertEqual(surface.send(.cancelled, 0, .space, 4.01), [.cancelTimer(0)])
        _ = surface.send(.began, 0, .comma, 5)
        _ = surface.fire(0, 5.38)
        _ = surface.send(.began, 1, .letter("m"), 5.39)
        XCTAssertEqual(surface.send(.ended, 0, .comma, 5.40), [])
        let effects = surface.send(.ended, 1, .letter("m"), 5.41)
        guard effects.count == 1, case .summary(let report)? = effects.first else {
            return XCTFail("Expected only the summary on the 200th completed contact")
        }
        XCTAssertEqual(report.touches, 200)
        XCTAssertEqual(report.keys, 196)
        XCTAssertEqual(report.droppedOutside, 1)
        XCTAssertEqual(report.cancelled, 1)
        XCTAssertEqual(report.duringMenu, 2)
    }

    func testShortSpaceAndLongSpaceWhileComposingStillSendSpace() {
        var surface = Surface()
        XCTAssertEqual(surface.send(.began, 0, .space, 0), [.scheduleTimer(0, after: 0.35)])
        XCTAssertEqual(surface.send(.ended, 0, .space, 0.30), [.cancelTimer(0), .key(.space, at: 0.30, repeating: false)])
        XCTAssertEqual(surface.fire(0, 0.35, cursor: true), [])
        XCTAssertEqual(surface.send(.began, 1, .space, 1), [.scheduleTimer(1, after: 0.35)])
        XCTAssertEqual(surface.fire(1, 1.35), [])
        XCTAssertFalse(surface.tracker.cursorActive)
        XCTAssertEqual(surface.send(.ended, 1, .space, 1.4), [.key(.space, at: 1.4, repeating: false)])
    }

    func testCursorStartsAtLatestSpacePositionAndTracksOutsideTheKeys() {
        var surface = Surface()
        let space = surface.point(.space)
        let within = CGPoint(x: space.x + 10, y: space.y)
        _ = surface.send(.began, 0, .space, 0)
        _ = surface.tracker.handle(.moved, id: 0, point: within, time: 0.2, layout: surface.layout)
        XCTAssertEqual(surface.fire(0, 0.35, cursor: true), [.cursorBegan(x: within.x, at: 0.35)])
        XCTAssertTrue(surface.tracker.cursorActive)
        XCTAssertNil(surface.tracker.pressed)
        XCTAssertEqual(surface.send(.began, 1, .backspace, 0.36), [])
        XCTAssertEqual(surface.send(.ended, 1, .backspace, 0.37), [])
        XCTAssertEqual(surface.tracker.globeBegan(at: 0.38), [])
        let outside = CGPoint(x: 28, y: 0)
        XCTAssertEqual(surface.tracker.handle(.moved, id: 0, point: outside, time: 0.4, layout: nil),
                       [.cursorMoved(x: outside.x, at: 0.4)])
        XCTAssertEqual(surface.tracker.handle(.ended, id: 0, point: outside, time: 0.41, layout: nil),
                       [.cursorMoved(x: outside.x, at: 0.41), .cursorEnded(cancelled: false)])
        XCTAssertFalse(surface.tracker.cursorActive)
    }

    func testSpaceOverlapCancelsCursorTimerAndCursorCancellationAndResetExit() {
        var surface = Surface()
        _ = surface.send(.began, 0, .space, 0)
        XCTAssertEqual(surface.send(.began, 1, .letter("m"), 0.34),
                       [.cancelTimer(0), .key(.space, at: 0.34, repeating: false)])
        XCTAssertEqual(surface.fire(0, 0.35, cursor: true), [])
        XCTAssertEqual(surface.send(.ended, 1, .letter("m"), 0.36), [.key(.letter("m"), at: 0.36, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .space, 0.37), [])

        _ = surface.send(.began, 0, .space, 1)
        _ = surface.fire(0, 1.35, cursor: true)
        XCTAssertEqual(surface.send(.cancelled, 0, .space, 1.36), [.cursorEnded(cancelled: true)])
        XCTAssertFalse(surface.tracker.cursorActive)
        _ = surface.send(.began, 0, .space, 2)
        _ = surface.fire(0, 2.35, cursor: true)
        _ = surface.send(.began, 1, .letter("a"), 2.36)
        XCTAssertEqual(surface.tracker.reset(), [.cursorEnded(cancelled: true)])
        XCTAssertEqual(surface.send(.ended, 0, .space, 2.37), [])
        XCTAssertEqual(surface.send(.ended, 1, .letter("a"), 2.38), [])
    }

    func testTwentyQueuedTapsKeepEveryKeyAfterASlowCallback() {
        var surface = Surface()
        var clock: TimeInterval = 0
        let keys = "nihaoshijiezaijianwo".unicodeScalars.map(KeyboardKey.letter)
        XCTAssertEqual(keys.count, 20)

        _ = surface.send(.began, -1, .enter, clock)
        for effect in surface.send(.ended, -1, .enter, clock) {
            if case .key(.enter, _, _, _) = effect { clock += 1 }
        }
        XCTAssertEqual(clock, 1)

        // The simulated entry point was blocked for one second. Dispatch every input
        // accumulated while it was busy with its original event timestamp.
        var output: [Tracker.Effect] = []
        var expected: [Tracker.Effect] = []
        for (id, key) in keys.enumerated() {
            let time = Double(id + 1) * 0.02
            output += surface.send(.began, id, key, time)
            if id > 0 {
                output += surface.send(.ended, id - 1, keys[id - 1], time + 0.005)
                expected.append(.key(keys[id - 1], at: time, repeating: false))
            }
        }
        XCTAssertLessThan(0.41, clock)
        output += surface.send(.ended, 19, keys[19], 0.41)
        expected.append(.key(keys[19], at: 0.41, repeating: false))
        XCTAssertEqual(output, expected)
    }

    func testPressFeedbackPrecedesOverlapAndImmediateDelete() {
        var surface = Surface()
        _ = surface.send(.began, 0, .letter("a"), 1)
        let effects = surface.send(.began, 1, .backspace, 2)
        var submitted = false
        var delivered: [Tracker.Effect] = []
        Tracker.deliverPress(effects, submitFeedback: {
            XCTAssertEqual(surface.tracker.pressed, .backspace)
            XCTAssertTrue(delivered.isEmpty)
            submitted = true
        }, apply: {
            XCTAssertTrue(submitted)
            delivered = $0
        })
        XCTAssertEqual(delivered, [.key(.letter("a"), at: 2, repeating: false),
                                   .scheduleTimer(1, after: DeleteRepeat.delay),
                                   .key(.backspace, at: 2, repeating: false)])
        XCTAssertEqual(surface.send(.ended, 0, .letter("a"), 3), [])
    }

    func testShiftSingleAndDoubleTapUseDownTimeWithNoReleaseAction() {
        var surface = Surface()
        var state = KeyState()
        func apply(_ effects: [Tracker.Effect]) {
            for effect in effects {
                if case let .key(key, at, repeating, held) = effect {
                    _ = state.tap(key, at: at, repeating: repeating, heldShift: held)
                }
            }
        }
        apply(surface.send(.began, 0, .shift, 1))
        XCTAssertEqual(state.shift, .once)
        XCTAssertEqual(surface.send(.ended, 0, .shift, 1.2), [])
        apply(surface.send(.began, 1, .shift, 1.3))
        XCTAssertEqual(state.shift, .locked)
        XCTAssertEqual(surface.send(.ended, 1, .shift, 2), [])
        apply(surface.send(.began, 2, .shift, 3))
        XCTAssertEqual(state.shift, .lower)
        XCTAssertEqual(surface.send(.ended, 2, .shift, 3.1), [])
    }

    func testHeldShiftReleasedBeforeLetterRetainsOnlyThatLettersModifier() {
        var surface = Surface()
        var state = KeyState()
        let down = surface.send(.began, 0, .shift, 1)
        _ = surface.send(.began, 1, .letter("a"), 2)
        let released = surface.send(.ended, 0, .shift, 3)
        let first = surface.send(.ended, 1, .letter("a"), 4)
        _ = surface.send(.began, 2, .letter("b"), 5)
        let next = surface.send(.ended, 2, .letter("b"), 6)
        let actions = (down + released + first + next).compactMap { effect -> InputAction? in
            switch effect {
            case let .key(key, time, repeating, held): return state.tap(key, at: time, repeating: repeating, heldShift: held)
            case .releaseHeldShift(let time): state.releaseHeldShift(pressedAt: time)
            default: break
            }
            return nil
        }
        XCTAssertEqual(actions, [.key(Key(character: "A", modifiers: .shift), 4), .key(Key(character: "b"), 6)])
    }

    func testPageKeysSwitchOnDownAndGlideTypesOnTemporaryPage() {
        for (from, toggle, to, target) in [
            (KeyboardPanel.letters, KeyboardKey.numbers, KeyboardPanel.numbers, KeyboardKey.digit("7")),
            (.numbers, .more, .symbols, .symbol("#")),
            (.symbols, .more, .numbers, .digit("3")),
            (.numbers, .alphabet, .letters, .letter("q")),
        ] {
            let old = Surface(panel: from)
            var new = Surface(panel: to)
            var state = KeyState()
            state.restorePanel(from)
            let down = new.tracker.handle(.began, id: 0, point: old.point(toggle), time: 1, layout: old.layout)
            XCTAssertEqual(down, [.key(toggle, at: 1, repeating: false)])
            _ = state.tap(toggle, at: 1)
            XCTAssertEqual(state.panel, to)
            XCTAssertEqual(new.tracker.handle(.ended, id: 0, point: old.point(toggle), time: 2, layout: new.layout), [])
            XCTAssertEqual(state.panel, to)

            state.restorePanel(from)
            _ = new.tracker.handle(.began, id: 1, point: old.point(toggle), time: 3, layout: old.layout)
            _ = state.tap(toggle, at: 3)
            XCTAssertEqual(new.send(.moved, 1, target, 4), [])
            XCTAssertEqual(new.tracker.pressed, target)
            let release = new.send(.ended, 1, target, 5)
            XCTAssertEqual(release, [.key(target, at: 5, repeating: false), .restorePanel(from)])
            for effect in release {
                if case let .restorePanel(panel) = effect { state.restorePanel(panel) }
            }
            XCTAssertEqual(state.panel, from)
        }
    }

    func testPageGlideDoesNotUndoPageAfterAnotherFingerStartsTyping() {
        var letters = Surface()
        let numbers = Surface(panel: .numbers)
        _ = letters.send(.began, 0, .numbers, 1)
        func send(_ phase: Tracker.Phase, _ id: Int, _ key: KeyboardKey, _ time: TimeInterval) -> [Tracker.Effect] {
            letters.tracker.handle(phase, id: id, point: numbers.point(key), time: time, layout: numbers.layout)
        }
        XCTAssertEqual(send(.moved, 0, .digit("1"), 2), [])
        XCTAssertEqual(send(.began, 1, .digit("2"), 3), [])
        XCTAssertEqual(send(.ended, 0, .digit("1"), 4), [])
        XCTAssertEqual(send(.ended, 1, .digit("2"), 5), [.key(.digit("2"), at: 5, repeating: false)])
    }
}
