import Foundation

public struct DocumentPosition: Equatable {
    public let document: UUID?
    public let before: String?
    public let after: String?
    public let selection: String?

    public init(document: UUID?, before: String?, after: String?, selection: String?) {
        self.document = document
        self.before = before.map { String($0.suffix(256)) }
        self.after = after.map { String($0.prefix(32)) }
        self.selection = selection.flatMap { $0.isEmpty ? nil : String($0.prefix(32)) }
    }

    public func inserting(_ text: String) -> Self {
        Self(document: document, before: before.map { $0 + text } ?? text, after: after, selection: nil)
    }

    public func deletingBackward() -> Self {
        let prefix = selection == nil ? before.map { String($0.dropLast()) } : before
        return Self(document: document, before: prefix, after: after, selection: nil)
    }

    /// Some hosts return a shorter window around the new cursor. Require an
    /// observable match, including text to the right when the host provides it.
    public func matchesOwnEdit(_ position: Self) -> Bool {
        guard document == position.document, selection == position.selection,
              let expected = before, let actual = position.before else { return false }
        let suffixMatches = expected.isEmpty || actual.isEmpty
            ? expected == actual : expected.hasSuffix(actual) || actual.hasSuffix(expected)
        guard suffixMatches else { return false }
        guard let after, let observed = position.after else { return true }
        return after.isEmpty || observed.isEmpty
            ? after == observed : after.hasPrefix(observed) || observed.hasPrefix(after)
    }

    /// A proxy can temporarily omit its prefix while an insertion is in flight.
    /// Keep the speculative prefix only while the other observable fields agree.
    public func isAwaitingOwnEdit(from original: Self, observed: Self) -> Bool {
        guard document == observed.document, original.document == observed.document,
              observed.before == nil || observed.before == original.before,
              observed.selection == original.selection || observed.selection == selection else { return false }
        guard let right = original.after, let observedRight = observed.after else { return true }
        return right.isEmpty || observedRight.isEmpty
            ? right == observedRight : right.hasPrefix(observedRight) || observedRight.hasPrefix(right)
    }
}
