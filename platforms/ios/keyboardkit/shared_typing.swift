import Foundation

/// A keyboard process loads one engine, settings file and learning store.
/// Only the current presentation can send actions to its reusable session.
@MainActor
public final class SharedTyping {
    private struct Loaded {
        let typing: Typing
        let at: TimeInterval
    }

    private let makeTyping: () -> Typing
    private var loaded: Loaded?
    private var listeners: [(TimeInterval) -> Void] = []
    private weak var owner: StartupInput?
    private var onReplacement: (() -> Void)?

    public var readyAt: TimeInterval? { loaded?.at }

    public init(makeTyping: @escaping () -> Typing) {
        self.makeTyping = makeTyping
    }

    public func load(onReady: @escaping (TimeInterval) -> Void) {
        if let loaded {
            onReady(loaded.at)
            return
        }
        listeners.append(onReady)
        guard listeners.count == 1 else { return }
        DispatchQueue.global(qos: .userInitiated).async { [self, makeTyping] in
            let typing = makeTyping()
            let at = ProcessInfo.processInfo.systemUptime
            DispatchQueue.main.async {
                self.loaded = Loaded(typing: typing, at: at)
                let listeners = self.listeners
                self.listeners.removeAll()
                for listener in listeners { listener(at) }
            }
        }
    }

    public func owns(_ input: StartupInput) -> Bool { owner === input }

    public func begin(_ input: StartupInput, onReplacement: @escaping () -> Void) {
        guard !owns(input) else { return }
        // Let a still-connected controller finish in its own document first.
        self.onReplacement?()
        owner?.detach()
        // Also handles an owner lost without a disappearance callback.
        loaded?.typing.resetSession()
        owner = input
        self.onReplacement = onReplacement
    }

    public func attach(_ input: StartupInput, host: InputHost, prepare: (Typing) -> Void = { _ in }) {
        guard owns(input), input.typing == nil, let loaded else { return }
        prepare(loaded.typing)
        input.ready(loaded.typing, host: host)
    }

    public func end(_ input: StartupInput) {
        guard owns(input) else { return }
        input.detach()
        owner = nil
        onReplacement = nil
    }
}
