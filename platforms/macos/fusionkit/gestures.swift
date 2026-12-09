import Foundation

public enum ShiftSide: Equatable {
    case left, right
}

public struct ShiftTap {
    private var press: (side: ShiftSide, time: TimeInterval, interruptions: UInt32)?

    public init() {}

    public mutating func cancel() { press = nil }

    public mutating func change(
        side: ShiftSide, down: Bool, otherModifier: Bool, time: TimeInterval,
        interruptions: UInt32, setting: ShiftToggle
    ) -> Bool {
        let previous = press
        cancel()
        guard !otherModifier,
              setting == .both || (setting == .left && side == .left) || (setting == .right && side == .right)
        else { return false }
        if down {
            // Some macOS 26 hosts deliver each Shift flagsChanged twice, about
            // 15 ms apart (M13). A second press of the same key is that copy,
            // not a new keystroke: keep timing from the first one. A press of
            // the other Shift still cancels the tap.
            if let previous, previous.side == side {
                press = previous
            } else if previous == nil {
                press = (side, time, interruptions)
            }
            return false
        }
        guard let previous, previous.side == side, previous.interruptions == interruptions else { return false }
        return (0...0.5).contains(time - previous.time)
    }
}

public enum PunctuationRepeatMode: UInt32 {
    case disabled = 0, track, continued
}

public struct PunctuationEdit {
    public let composition: Composition
    public let deleteBefore: Int
    public let suffix: String
}

public struct PunctuationStroke {
    public let keyCode: UInt16
    public let scalar: Unicode.Scalar
    public let time: TimeInterval
    public let mouseClicks: UInt32
    public let isRepeat: Bool

    public init(keyCode: UInt16, scalar: Unicode.Scalar, time: TimeInterval, mouseClicks: UInt32, isRepeat: Bool) {
        self.keyCode = keyCode
        self.scalar = scalar
        self.time = time
        self.mouseClicks = mouseClicks
        self.isRepeat = isRepeat
    }
}

public struct PunctuationCursor: Equatable {
    public let location: Int
    public let before: String

    public init(location: Int, before: String) {
        self.location = location
        self.before = before
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.location == rhs.location && lhs.before.utf16.elementsEqual(rhs.before.utf16)
    }

    fileprivate func ends(with suffix: String) -> Bool {
        before.utf16.suffix(suffix.utf16.count).elementsEqual(suffix.utf16)
    }
}

public struct PunctuationRepeatTracker {
    private var last: (stroke: PunctuationStroke, cursor: PunctuationCursor, suffix: String)?

    public init() {}

    public mutating func clear() { last = nil }

    public func mode(for stroke: PunctuationStroke, cursor: PunctuationCursor?, settings: Settings) -> PunctuationRepeatMode {
        // Both punctuation modes cycle (T64); only explicit English inserts.
        guard settings.punctuationRepeat, !settings.englishMode, !stroke.isRepeat else { return .disabled }
        guard let last, last.cursor == cursor, last.stroke.keyCode == stroke.keyCode,
              last.stroke.scalar == stroke.scalar, last.stroke.mouseClicks == stroke.mouseClicks,
              (0...Double(settings.punctuationRepeatMS) / 1000).contains(stroke.time - last.stroke.time)
        else { return .track }
        return .continued
    }

    public mutating func record(_ stroke: PunctuationStroke, cursor: PunctuationCursor?,
                                suffix: String, expectedEnd: Int?) {
        clear()
        guard !stroke.isRepeat, !suffix.isEmpty, let cursor, cursor.location == expectedEnd,
              cursor.ends(with: suffix) else { return }
        last = (stroke, cursor, suffix)
    }

    public func replacementRange(deleteBefore: Int, cursor: PunctuationCursor?) -> NSRange? {
        guard let last, let cursor, last.cursor == cursor, deleteBefore > 0,
              deleteBefore == last.suffix.unicodeScalars.count else { return nil }
        let length = last.suffix.utf16.count
        guard cursor.location >= length else { return nil }
        return NSRange(location: cursor.location - length, length: length)
    }

    // IMK does not return an edit status. Retry only when the host still
    // reports exactly the original cursor and text after the replacement.
    public func replace(
        _ text: String, deleteBefore: Int, cursor: PunctuationCursor?,
        insert: (String, NSRange?) -> Void, readCursor: () -> PunctuationCursor?
    ) -> Int? {
        guard let range = replacementRange(deleteBefore: deleteBefore, cursor: cursor) else {
            insert(text, nil)
            return nil
        }
        insert(text, range)
        guard let after = readCursor() else { return nil }
        if after == cursor {
            insert(text, nil)
            return nil
        }
        let end = range.location + text.utf16.count
        return after.location == end && after.ends(with: text) ? end : nil
    }
}
