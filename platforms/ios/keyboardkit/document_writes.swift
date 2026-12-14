import Foundation

/// UIKit coalesces proxy writes issued in one turn before sending them to the document.
public final class DocumentWriteGate {
    public enum Document: Equatable {
        case identified(UUID)
        case proxy(ObjectIdentifier)
    }

    public enum Kind: Equatable {
        case insert, delete, mark, unmark, move

        fileprivate func canFollow(_ previous: Self) -> Bool {
            switch (previous, self) {
            case (.insert, .insert), (.insert, .delete), (.delete, .insert), (.delete, .delete),
                 (.mark, .mark), (.mark, .unmark), (.move, .move):
                return true
            default:
                return false
            }
        }
    }

    private let schedule: (@escaping () -> Void) -> Void
    private let currentDocument: () -> Document?
    private var document: Document?
    private var last: Kind?
    private var pending: [(kind: Kind, write: () -> Void)] = []
    private var generation = 0

    public init(schedule: @escaping (@escaping () -> Void) -> Void, currentDocument: @escaping () -> Document?) {
        self.schedule = schedule
        self.currentDocument = currentDocument
    }

    @discardableResult
    public func submit(_ kind: Kind, to target: Document, _ write: @escaping () -> Void) -> Bool {
        discardIfChanged(to: target)
        document = target
        if !pending.isEmpty || last.map({ !kind.canFollow($0) }) == true {
            pending.append((kind, write))
            return true
        }
        perform(kind, write)
        return false
    }

    public func discardIfChanged(to target: Document?) {
        if target != document { reset() }
    }

    /// The old proxy is about to become unavailable. Drain its writes while it is still usable.
    public func finish(for target: Document?) {
        let writes = target == document ? pending : []
        reset()
        for entry in writes { entry.write() }
    }

    private func perform(_ kind: Kind, _ write: () -> Void) {
        let first = last == nil
        last = kind
        write()
        if first {
            let ticket = generation
            schedule { [weak self] in self?.endTurn(ticket) }
        }
    }

    private func endTurn(_ ticket: Int) {
        guard generation == ticket else { return }
        guard document == currentDocument() else { reset(); return }
        last = nil
        while let entry = pending.first, last.map({ entry.kind.canFollow($0) }) ?? true {
            pending.removeFirst()
            perform(entry.kind, entry.write)
        }
    }

    private func reset() {
        generation &+= 1
        document = nil
        last = nil
        pending.removeAll(keepingCapacity: true)
    }
}
