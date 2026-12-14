import CoreGraphics
import Foundation

public struct TouchTracker<ID: Hashable> {
    public static var cursorDelay: TimeInterval { 0.35 }

    public enum Phase {
        case began, moved, ended, cancelled
    }

    public enum Effect: Equatable {
        case key(KeyboardKey, at: TimeInterval, repeating: Bool, heldShift: Bool = false)
        case releaseHeldShift(pressedAt: TimeInterval)
        case restorePanel(KeyboardPanel)
        case bar(BarAction)
        case scheduleTimer(ID, after: TimeInterval)
        case cancelTimer(ID)
        case cursorBegan(x: CGFloat, at: TimeInterval)
        case cursorMoved(x: CGFloat, at: TimeInterval)
        case cursorEnded(cancelled: Bool)
        case summary(Summary)
    }

    public struct Summary: Equatable {
        public fileprivate(set) var touches = 0
        public fileprivate(set) var keys = 0
        public fileprivate(set) var droppedOutside = 0
        public fileprivate(set) var cancelled = 0
        public fileprivate(set) var duringMenu = 0
    }

    private struct Contact {
        let origin: KeyboardKey?
        let order: Int
        let pressedAt: TimeInterval
        var current: KeyboardKey?
        var holding = false
        var repeats = 0
        var sentKey = false
        var duringMenu = false
        var heldShift = false
        var usedAsShift = false
        var pageStart: (panel: KeyboardPanel, hit: CGRect)?
        var spaceX: CGFloat?
        var ignored = false

        func slideTarget(at point: CGPoint, in layout: KeyboardLayout?) -> KeyboardKey? {
            guard let pageStart, let layout, pageStart.panel != layout.panel, !pageStart.hit.contains(point),
                  let key = layout.frame(at: point)?.key, key.isPrintable || key == .comma else { return nil }
            return key
        }

        func target(at point: CGPoint, in layout: KeyboardLayout?) -> KeyboardKey? {
            if pageStart != nil { return slideTarget(at: point, in: layout) }
            guard let origin, let key = layout?.frame(at: point)?.key else { return nil }
            if origin.isPrintable { return key.isPrintable ? key : nil }
            return key == origin ? key : nil
        }
    }

    private var contacts: [ID: Contact] = [:]
    private var order = 0
    private var pendingKey: ID?
    private var pageContact: ID?
    private var menuOwner: ID?
    private var cursorContact: ID?
    private var summary = Summary()

    public private(set) var choices: [KeyFrame] = []
    public private(set) var selected: KeyboardKey?
    public var cursorActive: Bool { cursorContact != nil }

    public var pressed: KeyboardKey? {
        contacts.values.lazy.filter { !$0.duringMenu && $0.current != nil }
            .max { $0.order < $1.order }?.current
    }

    public init() {}

    public static func deliverPress(_ effects: [Effect], submitFeedback: () -> Void, apply: ([Effect]) -> Void) {
        submitFeedback()
        apply(effects)
    }

    public mutating func handle(_ phase: Phase, id: ID, point: CGPoint, time: TimeInterval,
                                layout: KeyboardLayout?, bar: BarLayout? = nil,
                                panel: CandidatePanelLayout? = nil) -> [Effect] {
        switch phase {
        case .began: return begin(id, point: point, time: time, layout: layout)
        case .moved: return move(id, point: point, time: time, layout: layout)
        case .ended: return end(id, point: point, time: time, layout: layout, bar: bar, panel: panel)
        case .cancelled: return cancel(id)
        }
    }

    private mutating func begin(_ id: ID, point: CGPoint, time: TimeInterval,
                                layout: KeyboardLayout?) -> [Effect] {
        guard contacts[id] == nil else { return [] }
        order += 1
        if cursorActive {
            contacts[id] = Contact(origin: nil, order: order, pressedAt: time, ignored: true)
            return []
        }
        if !choices.isEmpty {
            contacts[id] = Contact(origin: nil, order: order, pressedAt: time, duringMenu: true)
            if menuOwner == nil {
                menuOwner = id
                selected = choice(at: point)
            }
            return []
        }

        let frame = layout?.frame(at: point)
        let key = frame?.key
        var contact = Contact(origin: key, order: order, pressedAt: time, current: key)
        var effects = key == nil ? [] : commitPendingKey(at: time)
        if key != nil, let pageContact {
            // A second finger can type on the new page. Its key takes precedence
            // over returning to the old page when the first finger lifts.
            contacts[pageContact]?.pageStart = nil
            contacts[pageContact]?.current = nil
            self.pageContact = nil
        }
        if case .letter? = key,
           let shift = contacts.first(where: { !$0.value.duringMenu && $0.value.current == .shift })?.key {
            contact.heldShift = true
            contacts[shift]?.usedAsShift = true
        }
        if key?.commitsOnOverlap == true { pendingKey = id }
        if key == .backspace || key == .comma {
            contact.holding = true
            effects.append(.scheduleTimer(id, after: key == .backspace ? DeleteRepeat.delay : 0.38))
        }
        if key == .space, contacts.isEmpty {
            contact.holding = true
            contact.spaceX = point.x
            effects.append(.scheduleTimer(id, after: Self.cursorDelay))
        }
        if let key, key.actsOnPress {
            contact.sentKey = true
            if key.switchesPage, let layout, let frame {
                contact.pageStart = (layout.panel, frame.hit)
                pageContact = id
            }
            effects.append(.key(key, at: time, repeating: false))
        }
        contacts[id] = contact
        return effects
    }

    // The system input-mode button receives its touches outside the keyboard view.
    public mutating func globeBegan(at time: TimeInterval) -> [Effect] {
        guard choices.isEmpty, let id = pendingKey, let key = contacts[id]?.current,
              key == .space || key == .comma else { return [] }
        return commitPendingKey(at: time)
    }

    private mutating func commitPendingKey(at time: TimeInterval) -> [Effect] {
        guard let id = pendingKey else { return [] }
        pendingKey = nil
        guard var contact = contacts[id], let key = contact.current else { return [] }

        // Freeze the previous finger's current target before the newer one can lift.
        var effects: [Effect] = []
        if contact.holding { effects.append(.cancelTimer(id)) }
        contact.holding = false
        contact.sentKey = true
        contact.current = nil
        contacts[id] = contact
        effects.append(.key(key, at: time, repeating: false, heldShift: contact.heldShift))
        return effects
    }

    private mutating func move(_ id: ID, point: CGPoint, time: TimeInterval, layout: KeyboardLayout?) -> [Effect] {
        if cursorContact == id { return [.cursorMoved(x: point.x, at: time)] }
        guard var contact = contacts[id], !contact.ignored else { return [] }
        if menuOwner == id { selected = choice(at: point) }
        guard !contact.duringMenu,
              contact.origin?.isPrintable != true || pendingKey == id,
              !contact.sentKey || contact.origin == .backspace || contact.origin == .shift
                || contact.pageStart != nil else { return [] }
        contact.current = contact.target(at: point, in: layout)
        if contact.spaceX != nil { contact.spaceX = point.x }
        let cancelTimer = contact.holding && contact.current == nil
        if cancelTimer { contact.holding = false }
        contacts[id] = contact
        return cancelTimer ? [.cancelTimer(id)] : []
    }

    private mutating func end(_ id: ID, point: CGPoint, time: TimeInterval, layout: KeyboardLayout?,
                              bar: BarLayout?, panel: CandidatePanelLayout?) -> [Effect] {
        guard var contact = contacts.removeValue(forKey: id) else { return [] }
        if contact.ignored { return [] }
        if cursorContact == id {
            cursorContact = nil
            var effects: [Effect] = [.cursorMoved(x: point.x, at: time), .cursorEnded(cancelled: false)]
            if let report = finish(contact) { effects.append(.summary(report)) }
            return effects
        }
        var effects: [Effect] = contact.holding ? [.cancelTimer(id)] : []
        let wasPending = pendingKey == id
        if wasPending { pendingKey = nil }
        if pageContact == id { pageContact = nil }

        var key: KeyboardKey?
        var usedBar = false
        if contact.duringMenu {
            if menuOwner == id {
                key = choice(at: point)
                // A long press without a selection leaves the menu open for the next tap.
                if key != nil || contact.origin == nil { dismissMenu() }
                else {
                    menuOwner = nil
                    selected = nil
                }
            }
        } else if let pageStart = contact.pageStart {
            if let slid = contact.slideTarget(at: point, in: layout) {
                effects.append(.key(slid, at: time, repeating: false))
                effects.append(.restorePanel(pageStart.panel))
            }
        } else if !contact.sentKey {
            if contact.origin == nil {
                if let button = bar?.expand, button.rect.contains(point) {
                    effects.append(.bar(button.action))
                    usedBar = true
                } else if let button = panel?.filters.first(where: { $0.enabled && $0.rect.contains(point) }) {
                    effects.append(.bar(button.action))
                    usedBar = true
                }
            } else if contact.origin?.isPrintable == false || wasPending {
                key = contact.target(at: point, in: layout)
            }
        }
        if let key {
            contact.sentKey = true
            effects.append(.key(key, at: time, repeating: false, heldShift: contact.heldShift))
        }
        if contact.usedAsShift { effects.append(.releaseHeldShift(pressedAt: contact.pressedAt)) }
        let dropped = !usedBar && !contact.sentKey && !contact.duringMenu && !contact.usedAsShift
        if let report = finish(contact, dropped: dropped) { effects.append(.summary(report)) }
        return effects
    }

    private mutating func cancel(_ id: ID) -> [Effect] {
        guard let contact = contacts.removeValue(forKey: id) else { return [] }
        if contact.ignored { return [] }
        if pendingKey == id { pendingKey = nil }
        if pageContact == id { pageContact = nil }
        if menuOwner == id { dismissMenu() }
        var effects: [Effect] = contact.holding ? [.cancelTimer(id)] : []
        if cursorContact == id {
            cursorContact = nil
            effects.append(.cursorEnded(cancelled: true))
        }
        if contact.usedAsShift { effects.append(.releaseHeldShift(pressedAt: contact.pressedAt)) }
        if let report = finish(contact, cancelled: true) { effects.append(.summary(report)) }
        return effects
    }

    public func needsTimer(for id: ID) -> Bool { contacts[id]?.holding == true }

    public mutating func fireTimer(for id: ID, at time: TimeInterval, layout: KeyboardLayout?,
                                  englishPunctuation: Bool, canStartCursor: Bool = false) -> [Effect] {
        guard var contact = contacts[id], contact.holding, !contact.duringMenu, let layout else { return [] }
        if contact.current == .backspace {
            contact.sentKey = true
            contact.repeats += 1
            contacts[id] = contact
            return [.key(.backspace, at: time, repeating: true),
                    .scheduleTimer(id, after: DeleteRepeat.interval(after: contact.repeats))]
        }
        if contact.current == .space {
            contact.holding = false
            guard canStartCursor, contacts.count == 1, let x = contact.spaceX else {
                contacts[id] = contact
                return []
            }
            contact.current = nil
            contacts[id] = contact
            cursorContact = id
            pendingKey = nil
            return [.cursorBegan(x: x, at: time)]
        }
        guard contact.current == .comma, let comma = layout.keys.first(where: { $0.key == .comma }) else { return [] }
        choices = layout.punctuationChoices(for: comma, english: englishPunctuation)
        menuOwner = id
        pendingKey = nil
        pageContact = nil
        var effects: [Effect] = []
        for other in Array(contacts.keys) {
            if other != id, contacts[other]?.holding == true { effects.append(.cancelTimer(other)) }
            contacts[other]?.duringMenu = true
            contacts[other]?.holding = false
        }
        return effects
    }

    public mutating func reset() -> [Effect] {
        var effects: [Effect] = []
        if cursorActive { effects.append(.cursorEnded(cancelled: true)) }
        for contact in contacts.values.sorted(by: { $0.order < $1.order }) {
            guard !contact.ignored else { continue }
            if let report = finish(contact, cancelled: true) { effects.append(.summary(report)) }
        }
        for (id, contact) in contacts where contact.holding { effects.append(.cancelTimer(id)) }
        contacts.removeAll()
        cursorContact = nil
        pendingKey = nil
        pageContact = nil
        dismissMenu()
        return effects
    }

    private func choice(at point: CGPoint) -> KeyboardKey? {
        choices.first { $0.hit.contains(point) }?.key
    }

    private mutating func dismissMenu() {
        choices.removeAll()
        menuOwner = nil
        selected = nil
    }

    private mutating func finish(_ contact: Contact, dropped: Bool = false, cancelled: Bool = false) -> Summary? {
        summary.touches += 1
        if contact.sentKey { summary.keys += 1 }
        if dropped { summary.droppedOutside += 1 }
        if cancelled { summary.cancelled += 1 }
        if contact.duringMenu { summary.duringMenu += 1 }
        guard summary.touches == 200 else { return nil }
        let report = summary
        summary = Summary()
        return report
    }
}

private extension KeyboardKey {
    var commitsOnOverlap: Bool { isPrintable || self == .space || self == .comma }
    var switchesPage: Bool { self == .numbers || self == .more || self == .alphabet }
    var actsOnPress: Bool { switchesPage || self == .backspace || self == .shift }

    var isPrintable: Bool {
        switch self {
        case .letter, .digit, .symbol: return true
        default: return false
        }
    }
}
