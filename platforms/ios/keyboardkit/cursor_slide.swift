import CoreGraphics
import Foundation

/// Turns a drag on the space key into caret offsets.
///
/// UIKit text views count an offset in UTF-16 units and WebKit counts whole characters, so the
/// first longer character is crossed one step at a time to see which of the two it is.
/// After a move the proxy shows its own guess, sometimes the old context again, and only then
/// what the host did. Only a report that has stayed put is taken as the answer.
public struct CursorSlide {
    static let reportTimeout: TimeInterval = 0.15
    static let quietTime: TimeInterval = 0.03

    private enum Unit { case character, utf16 }

    /// The caret stays put until the host has answered or the answer is overdue.
    private enum Wait {
        /// Earlier moves are still under way. Their late reports must not answer a probe.
        case settling
        /// The readable text ends here. The document may go on, for example after a line break.
        case edge(sign: Int)
        case probe(end: DocumentPosition, split: DocumentPosition, rest: Int)
    }

    public private(set) var document: DocumentWriteGate.Document?
    public private(set) var position: DocumentPosition?
    private var observed: DocumentPosition?
    private var changedAt: TimeInterval = 0
    private var movedFrom: DocumentPosition?
    private var movedAt: TimeInterval = 0
    private var unit: Unit?
    private var wait: Wait?
    private var documentEnd: Int?
    private var sample: (x: CGFloat, time: TimeInterval)?
    private var distance: CGFloat = 0

    public var isSliding: Bool { sample != nil }
    public var isWaiting: Bool { wait != nil }

    public init() {}

    public mutating func start(document: DocumentWriteGate.Document, position: DocumentPosition,
                               x: CGFloat, at time: TimeInterval) {
        let known = self.document == document ? unit : nil
        self = Self()
        unit = known
        self.document = document
        self.position = position
        observed = position
        sample = (x, time)
        movedAt = time
    }

    /// Same-document selection and text callbacks are observations of the drag.
    public func ownsCallbacks(from document: DocumentWriteGate.Document) -> Bool {
        self.document == document && (isSliding || isWaiting)
    }

    /// Returns the offset to send to the host, or 0.
    public mutating func moved(to x: CGFloat, at time: TimeInterval) -> Int {
        guard let previous = sample else { return 0 }
        sample = (x, max(time, previous.time))
        let delta = x - previous.x
        guard delta != 0 else { return 0 }
        let seconds = time - previous.time
        distance += delta * Self.gain(for: seconds > 0 ? abs(delta) / seconds : 0)
        if let documentEnd, distance * CGFloat(documentEnd) > 0 { distance = 0 }
        // By now the host has answered every earlier move. Trust it over the prediction.
        if wait == nil, time - movedAt >= Self.reportTimeout, let observed { position = observed }
        return drain(at: time)
    }

    public mutating func release(cancelled: Bool = false) {
        sample = nil
        switch wait {
        case .probe: if cancelled { distance = 0 }
        case .settling where !cancelled: break
        default:
            wait = nil
            distance = 0
        }
    }

    /// Call for every host callback, and repeatedly while `isWaiting`.
    public mutating func observe(_ current: DocumentPosition, at time: TimeInterval) -> Int {
        if current != observed { changedAt = time }
        observed = current
        // Only a host that counts UTF-16 units can leave half a character behind.
        if current.before?.last == "\u{FFFD}" { unit = .utf16 }
        let expected = position.map { Self.matches(current, $0) } == true
        guard let wait else {
            if expected { position = current }
            return 0
        }
        let quiet = current == movedFrom ? 0 : time - max(movedAt, changedAt)
        let overdue = time - movedAt >= Self.reportTimeout
        var rest = 0
        switch wait {
        case .settling:
            // WebKit's context has an extra space after a line break, so its reports can keep
            // missing the prediction.
            guard expected || overdue || quiet >= Self.quietTime else { return 0 }
            position = current
        case .edge(let sign):
            guard overdue || quiet >= Self.quietTime else { return 0 }
            position = current
            if current == movedFrom {
                documentEnd = sign
                if distance * CGFloat(sign) > 0 { distance = 0 }
            }
        case let .probe(end, split, remainder):
            if Self.matches(current, end), quiet >= 2 * Self.quietTime {
                unit = .character
                position = current
            } else {
                guard overdue || Self.matches(current, split) else { return 0 }
                unit = .utf16
                position = end
                rest = remainder
            }
        }
        self.wait = nil
        let offset = rest + drain(at: time)
        if !isSliding && !isWaiting { distance = 0 }
        return offset
    }

    static func gain(for speed: CGFloat) -> CGFloat {
        switch speed {
        case ...150: return 1
        case ...300: return 1 + (speed - 150) * 0.7 / 150
        case ...1000: return 1.7 + (speed - 300) * 0.4 / 700
        default: return 2.1
        }
    }

    private mutating func drain(at time: TimeInterval) -> Int {
        guard wait == nil, var caret = position, let observed else { return 0 }
        let sign = distance < 0 ? -1 : 1
        var offset = 0
        func character(at position: DocumentPosition) -> Character? {
            sign > 0 ? position.after?.first : position.before?.last
        }
        while abs(distance) >= 8 {
            if caret.before == nil && caret.after == nil {
                // Nothing to go by. The host decides where each step lands.
                let steps = Int(distance / 8)
                distance -= CGFloat(steps) * 8
                offset += steps
                break
            }
            let next = character(at: caret)
            let width: CGFloat = next.map { $0.isASCII || $0.isNewline } ?? true ? 8 : 16
            guard abs(distance) >= width else { break }
            if let next, next.utf16.count == 1 || unit != nil {
                distance -= CGFloat(sign) * width
                offset += unit == .utf16 ? sign * next.utf16.count : sign
                caret = Self.crossing(next, from: caret, sign: sign)
                continue
            }
            guard offset == 0, observed == caret || Self.matches(observed, caret) else {
                wait = .settling
                break
            }
            if next == nil, character(at: observed) != nil {
                // Only the window ended, and the host has sent a newer one.
                caret = observed
                continue
            }
            distance -= CGFloat(sign) * width
            offset = sign
            if let next {
                wait = .probe(end: Self.crossing(next, from: caret, sign: sign),
                              split: Self.splitting(next, from: caret, sign: sign),
                              rest: sign * (next.utf16.count - 1))
            } else {
                wait = .edge(sign: sign)
            }
            break
        }
        position = caret
        if offset != 0 {
            documentEnd = nil
            movedAt = time
            movedFrom = observed
        }
        return offset
    }

    private static func crossing(_ character: Character, from caret: DocumentPosition, sign: Int) -> DocumentPosition {
        let piece = String(character)
        if sign > 0 {
            return DocumentPosition(document: caret.document, before: caret.before.map { $0 + piece } ?? piece,
                                    after: caret.after.map { String($0.dropFirst()) }, selection: nil)
        }
        return DocumentPosition(document: caret.document, before: caret.before.map { String($0.dropLast()) },
                                after: caret.after.map { piece + $0 } ?? piece, selection: nil)
    }

    /// The contexts one UTF-16 unit into a character. A lone surrogate decodes as U+FFFD,
    /// which is also how the proxy reports it.
    private static func splitting(_ character: Character, from caret: DocumentPosition, sign: Int) -> DocumentPosition {
        let units = Array(character.utf16)
        let cut = sign > 0 ? 1 : units.count - 1
        let whole = (before: sign > 0 ? caret.before : caret.before.map { String($0.dropLast()) },
                     after: sign > 0 ? caret.after.map { String($0.dropFirst()) } : caret.after)
        return DocumentPosition(document: caret.document,
                                before: (whole.before ?? "") + String(decoding: units[..<cut], as: UTF16.self),
                                after: String(decoding: units[cut...], as: UTF16.self) + (whole.after ?? ""), selection: nil)
    }

    /// Hosts can grow or shrink the context window after moving the caret. An empty
    /// prediction says only that the old window was used up, so the other side decides.
    private static func matches(_ current: DocumentPosition, _ expected: DocumentPosition) -> Bool {
        var compared = false
        if let predicted = expected.before, !predicted.isEmpty {
            guard let actual = current.before, !actual.isEmpty,
                  actual.hasSuffix(predicted) || predicted.hasSuffix(actual) else { return false }
            compared = true
        }
        if let predicted = expected.after, !predicted.isEmpty {
            guard let actual = current.after, !actual.isEmpty,
                  actual.hasPrefix(predicted) || predicted.hasPrefix(actual) else { return false }
            compared = true
        }
        return compared
    }
}
