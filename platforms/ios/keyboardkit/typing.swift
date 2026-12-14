import Foundation
import FusionKit

public enum KeyboardKey: Equatable, Hashable {
    case letter(Unicode.Scalar), symbol(Unicode.Scalar), digit(Unicode.Scalar)
    case backspace, space, enter, shift, english, numbers, more, alphabet, globe, comma

    public func sessionKey(capitalized: Bool = false, repeating: Bool = false) -> Key? {
        switch self {
        case .letter(let scalar):
            if capitalized, (97...122).contains(scalar.value), let upper = Unicode.Scalar(scalar.value - 32) {
                return Key(character: upper, modifiers: .shift)
            }
            return Key(character: scalar)
        case .symbol(let scalar): return Key(character: scalar)
        case .comma: return Key(character: ",")
        case .space: return Key(character: " ")
        case .backspace: return Key(.backspace, modifiers: repeating ? .repeating : [])
        case .enter: return Key(.enter)
        default: return nil
        }
    }
}

public enum ShiftState: Equatable {
    case lower, once, locked
}

public enum KeyboardPanel: Equatable {
    case letters, numbers, symbols
}

public struct KeyState {
    public private(set) var panel: KeyboardPanel = .letters
    public private(set) var shift: ShiftState = .lower
    private var lastShift: (time: TimeInterval, canLock: Bool)?

    public init() {}

    public mutating func tap(_ key: KeyboardKey, at time: TimeInterval, repeating: Bool = false,
                             heldShift: Bool = false) -> InputAction? {
        if key == .shift {
            let doubleTap = lastShift.map { $0.canLock && (0...0.32).contains(time - $0.time) } ?? false
            switch shift {
            case .lower: shift = .once
            case .once: shift = doubleTap ? .locked : .lower
            case .locked: shift = .lower
            }
            lastShift = shift == .once ? (time, true) : nil
            return nil
        }
        lastShift?.canLock = false
        switch key {
        case .numbers: panel = .numbers
        case .more: panel = panel == .numbers ? .symbols : .numbers
        case .alphabet: panel = .letters
        case .english: return .toggleEnglish
        case .digit(let scalar): return .digit(scalar)
        default:
            guard let translated = key.sessionKey(capitalized: heldShift || shift != .lower, repeating: repeating) else {
                return nil
            }
            if case .letter = key, shift == .once { resetShift() }
            return .key(translated, time)
        }
        return nil
    }

    public mutating func releaseHeldShift(pressedAt time: TimeInterval) {
        if shift == .once, lastShift?.time == time { resetShift() }
    }

    public mutating func restorePanel(_ panel: KeyboardPanel) { self.panel = panel }

    public mutating func resetShift() {
        shift = .lower
        lastShift = nil
    }
}

public enum DeleteRepeat {
    public static let delay: TimeInterval = 0.42

    public static func interval(after count: Int) -> TimeInterval {
        switch count {
        case ..<5: return 0.11
        case ..<13: return 0.075
        default: return 0.045
        }
    }
}

public enum InputAction: Equatable {
    case key(Key, TimeInterval)
    case digit(Unicode.Scalar)
    case select(Int)
    case filter(Language)
    case language, nextPage, previousPage, toggleEnglish, finish
}

public protocol InputHost: AnyObject {
    var beforeInput: String? { get }
    var hasSelection: Bool { get }
    func insertText(_ text: String)
    func setMarkedText(_ text: String, selectedRange: NSRange)
    func unmarkText()
    func deleteBackward()
}

public enum InputIssue: String {
    case dictionary = "dictionary-open"
    case session = "session-update"
    case memory = "memory-write"
    case memoryClear = "memory-clear"
}

public struct ReadingCadence {
    // An input burst faster than 60 Hz can only present its newest mark this frame.
    public static let frameInterval: TimeInterval = 1.0 / 60
    private var lastKeyAt: TimeInterval?
    private var lastWriteReturnedAt: TimeInterval?

    public init() {}

    public mutating func shouldDefer(keyAt time: TimeInterval, alreadyQueued: Bool) -> Bool {
        let sharesFrame = lastKeyAt.map { time - $0 < Self.frameInterval } ?? false
        let arrivedDuringWrite = lastWriteReturnedAt.map { time < $0 } ?? false
        lastKeyAt = time
        return alreadyQueued || sharesFrame || arrivedDuringWrite
    }

    public mutating func didWrite(returnedAt time: TimeInterval) { lastWriteReturnedAt = time }
}

/// Construct on the loader queue, then use exclusively on the keyboard's main thread.
public final class Typing {
    public private(set) var lastEngineKeyTime: TimeInterval?
    public private(set) var lastLearningTime: TimeInterval = 0
    public private(set) var didCommit = false
    public private(set) var hasPendingPrediction = false
    public private(set) var settings: Settings
    public private(set) var composition: Composition?
    public private(set) var dictionaryFailed = false
    public private(set) var memoryUnsaved = false
    public private(set) var memoryAttached = false
    public private(set) var containerWritable: Bool?
    private let engine: Engine?
    private let session: Session?
    private let preferences: KeyboardPreferences
    private var loadedSettings: Settings
    private var markedText: String?
    private var pendingReading: String?
    public var hasPendingReading: Bool { pendingReading != nil }
    private struct PartialChoice {
        let candidate: Candidate
        let page: Int
        let filter: Language
    }
    private var partialChoices: [PartialChoice] = []
    private let diagnostic: (InputIssue) -> Void
    private var memoryPathFailed = false
    private var lastPunctuation: (scalar: Unicode.Scalar, time: TimeInterval, before: String, suffix: String)?
    private var lastCommitLanguage: Language?

    public init(
        dictionary: URL, directory: URL? = nil, settings initial: Settings? = nil,
        groupContainer: @escaping () -> URL? = { nil },
        diagnostic: @escaping (InputIssue) -> Void = { _ in }
    ) {
        let preferences = KeyboardPreferences(local: directory, groupContainer: groupContainer)
        self.preferences = preferences
        self.diagnostic = diagnostic
        settings = initial ?? preferences.load().settings
        loadedSettings = settings

        do {
            let loaded = try Engine(settings: Self.engineSettings(settings))
            try loaded.attachDictionaries(at: dictionary)
            let created = try loaded.makeStagedCommitSession()
            _ = try created.setEnglishMode(settings.englishMode)
            engine = loaded
            session = created
        } catch {
            engine = nil
            session = nil
            dictionaryFailed = true
            diagnostic(.dictionary)
        }

        if let directory {
            let probe = directory.appendingPathComponent(".write-test-" + UUID().uuidString)
            do {
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
                defer { try? FileManager.default.removeItem(at: probe) }
                try Data([0]).write(to: probe, options: .withoutOverwriting)
                containerWritable = true
            } catch {
                containerWritable = false
            }
            if let engine {
                do {
                    try engine.setMemoryFile(directory.appendingPathComponent("memory.log"))
                } catch {
                    memoryPathFailed = (try? engine.memoryStatus().lastError) == nil
                }
                pollMemory()
            }
        }
    }

    public func pollMemory(maintain: Bool = false) {
        guard let engine else { return }
        if maintain {
            do { _ = try engine.maintainMemory() }
            catch { diagnostic(.memory) }
        }
        _ = try? session?.takeMemoryStatusChanged()
        let status = try? engine.memoryStatus()
        memoryAttached = status?.fileAttached == true
        let unsaved = memoryPathFailed || containerWritable == false || status?.lastError != nil
        if unsaved && !memoryUnsaved { diagnostic(.memory) }
        memoryUnsaved = unsaved
    }

    public func prepareAppearance(
        source: (KeyboardPreferences.Source) -> Void, cleared: (UUID) -> Void
    ) {
        let loaded = preferences.load()
        source(loaded.source)
        if loaded.settings != loadedSettings {
            var next = loaded.settings
            if next.englishMode == loadedSettings.englishMode { next.englishMode = settings.englishMode }
            if replaceSettings(next) { loadedSettings = loaded.settings }
        }
        do {
            if let request = try preferences.processClear(clearMemory) { cleared(request) }
        } catch {
            diagnostic(.memoryClear)
        }
    }

    /// The candidate bar scrolls, so no character key turns a page here and `<` can commit 《
    /// while composing (T76). The stored settings keep the values shared with the Mac.
    private static func engineSettings(_ settings: Settings) -> Settings {
        var settings = settings
        settings.pagingArrows = false
        settings.pagingMinusEqual = false
        settings.pagingBrackets = false
        return settings
    }

    // Settings are applied between presentations, before replaying queued keys.
    @discardableResult
    func replaceSettings(_ next: Settings) -> Bool {
        do {
            try engine?.update(Self.engineSettings(next))
            if next.englishMode != settings.englishMode { _ = try session?.setEnglishMode(next.englishMode) }
            settings = next
            return true
        } catch {
            diagnostic(.session)
            return false
        }
    }

    /// Preview an ordinary press on an idle session sharing the engine.
    /// The live session keeps its composition, prediction and punctuation cycle.
    public func commaTitle(before: String?) -> String {
        punctuationTitle(",", before: before)
    }

    /// What a single press of each punctuation key commits now, when it differs from the key itself.
    public func punctuationTitles(on panel: KeyboardPanel, before: String?) -> [Unicode.Scalar: String] {
        guard panel != .letters, !settings.englishMode, !dictionaryFailed else { return [:] }
        var titles: [Unicode.Scalar: String] = [:]
        for scalar in KeyboardLayout.punctuationKeys(on: panel) {
            let title = punctuationTitle(scalar, before: before)
            if title != String(scalar) { titles[scalar] = title }
        }
        return titles
    }

    private func punctuationTitle(_ scalar: Unicode.Scalar, before: String?) -> String {
        let literal = String(scalar)
        guard !settings.englishMode, let engine else { return literal }
        if joinsReading(scalar) { return literal }
        let candidate = composition?.isActive == true ? composition?.candidates.first : nil
        return (try? engine.punctuation(scalar, before: before, last: lastCommitLanguage ?? .auto,
                                        candidate: candidate?.language ?? .auto)) ?? literal
    }

    /// Some keys join the reading, such as an apostrophe or the dots of an address.
    private func joinsReading(_ scalar: Unicode.Scalar) -> Bool {
        guard let engine, let composition, composition.isActive else { return false }
        return (try? engine.commitsPunctuation(scalar, keys: composition.remaining)) == false
    }

    @discardableResult
    private func clearMemory() -> Bool {
        guard let engine, containerWritable == true, memoryAttached else { return false }
        defer { pollMemory() }
        do {
            if settings.incognito {
                // An explicit, confirmed reset has to reach the disk even in incognito mode.
                var writable = settings
                writable.incognito = false
                try engine.update(Self.engineSettings(writable))
                defer { try? engine.update(Self.engineSettings(settings)) }
                try engine.clearMemory()
            } else {
                try engine.clearMemory()
            }
            return true
        } catch {
            diagnostic(.memoryClear)
            return false
        }
    }

    public func send(_ action: InputAction, to host: InputHost, deferReading: Bool = false,
                     deferPrediction: Bool = false) {
        lastEngineKeyTime = nil
        lastLearningTime = 0
        didCommit = false
        discardPendingPrediction()
        if action == .finish {
            finish(host)
            return
        }
        if action == .toggleEnglish {
            do {
                if let session { try apply(session.setEnglishMode(!settings.englishMode), to: host) }
                settings.englishMode.toggle()
                lastPunctuation = nil
            } catch {
                diagnostic(.session)
            }
            return
        }
        guard let session else {
            Self.sendVerbatim(action, to: host)
            return
        }

        defer { pollMemory() }
        do {
            switch action {
            case let .key(key, time):
                try send(key, at: time, session: session, to: host, deferReading: deferReading)
            case let .digit(period) where period == "." && joinsReading(period):
                try send(Key(character: period), at: 0, session: session, to: host, deferReading: deferReading)
            case let .digit(digit):
                try writeLiteral(digit, session: session, to: host)
            case let .select(index):
                guard composition?.candidates.indices.contains(index) == true else { return }
                lastPunctuation = nil
                let candidate = composition?.candidates[index]
                let context = context(host)
                if let result = try? measureEngine({ try session.select(index, context: context) }) {
                    apply(result, to: host, candidate: candidate)
                } else {
                    // A prediction can become stale if the host changed its context.
                    finish(host)
                }
            case .language, .previousPage, .nextPage:
                let kind: Key.Kind = action == .language ? .tab : (action == .nextPage ? .pageDown : .pageUp)
                try send(Key(kind), at: 0, session: session, to: host)
            case .filter(let language):
                try filter(language, session: session, host: host)
            case .finish, .toggleEnglish:
                break
            }
            if !deferPrediction { _ = publishPendingPrediction() }
        } catch {
            diagnostic(.session)
            finish(host)
            Self.sendVerbatim(action, to: host)
        }
    }

    public func discardPendingPrediction() {
        hasPendingPrediction = false
    }

    /// The host owns the idle deadline and must discard this work on a new edit or caret move.
    @discardableResult
    public func publishPendingPrediction() -> TimeInterval? {
        guard hasPendingPrediction, let session else { return nil }
        discardPendingPrediction()
        let started = ProcessInfo.processInfo.systemUptime
        do { composition = try session.publishPrediction() }
        catch { diagnostic(.session) }
        return ProcessInfo.processInfo.systemUptime - started
    }

    private func measureEngine<Result>(_ edit: () throws -> Result) rethrows -> Result {
        let started = ProcessInfo.processInfo.systemUptime
        defer {
            let elapsed = ProcessInfo.processInfo.systemUptime - started
            lastEngineKeyTime = (lastEngineKeyTime ?? 0) + elapsed
        }
        return try edit()
    }

    /// Flush pending keystrokes as text if the host moves before loading finishes.
    public static func sendVerbatim(_ action: InputAction, to host: InputHost) {
        switch action {
        case let .key(key, _): fallback(key, to: host)
        case let .digit(digit): host.insertText(String(digit))
        default: break
        }
    }

    private func context(_ host: InputHost) -> InputContext {
        InputContext(before: host.beforeInput.map { String($0.suffix(256)) }, allowLearning: !settings.incognito)
    }

    /// The shared session exposes relative paging. Walk to the requested page without
    /// publishing intermediate pages to the candidate strip or the document.
    public func goToPage(_ page: Int, host: InputHost) -> Bool {
        guard let session, let composition else { return false }
        do {
            let result = try pageView(page, from: composition, session: session, context: context(host))
            self.composition = result
            return result.page.index == page
        } catch {
            diagnostic(.session)
            finish(host)
            return false
        }
    }

    private func pageView(_ page: Int, from start: Composition, session: Session,
                          context: InputContext) throws -> Composition {
        var view = start
        while view.page.index != page {
            let forward = view.page.index < page
            guard forward ? view.page.hasNext : view.page.hasPrevious else { break }
            let next = try session.key(Key(forward ? .pageDown : .pageUp), context: context)
            guard next.page.index != view.page.index else { break }
            view = next
        }
        return view
    }

    private func cycleFilter(to language: Language, from start: Composition, session: Session,
                             context: InputContext) throws -> Composition {
        var view = start
        for _ in 0..<3 {
            if view.forcedLanguage == language { break }
            let next = try session.key(Key(.tab), context: context)
            guard next.forcedLanguage != view.forcedLanguage else { break }
            view = next
        }
        return view
    }

    private func filter(_ language: Language, session: Session, host: InputHost) throws {
        guard let start = composition, start.isActive, start.forcedLanguage != language else { return }
        let context = context(host)
        if language == .auto {
            composition = try automaticView(from: start, session: session, context: context)
        } else {
            let view = try cycleFilter(to: language, from: start, session: session, context: context)
            if view.forcedLanguage == language {
                composition = view
            } else if start.forcedLanguage == .auto {
                composition = try automaticView(from: view, session: session, context: context)
            } else {
                composition = try cycleFilter(to: start.forcedLanguage, from: view, session: session, context: context)
            }
        }
    }

    /// A key edit resets the session's forced language. Reverse the edit before exposing
    /// any result. At the key limit, undo and restore a key or the last partial choice.
    private func automaticView(from start: Composition, session: Session,
                               context: InputContext) throws -> Composition {
        guard start.forcedLanguage != .auto else { return start }
        if !start.isCompositionFull {
            _ = try session.key(Key(character: "a"), context: context)
            return try session.key(Key(.backspace), context: context)
        }
        var view = try session.key(Key(.backspace), context: context)
        if view.selected == start.selected, let last = start.remaining.unicodeScalars.last {
            return try session.key(Key(character: last), context: context)
        }
        if let choice = partialChoices.last {
            view = try cycleFilter(to: choice.filter, from: view, session: session, context: context)
            view = try pageView(choice.page, from: view, session: session, context: context)
            if let index = view.candidates.firstIndex(of: choice.candidate) {
                return try session.select(index, context: context)
            }
        }
        throw KeyboardDiagnostics.Failure("could not restore the partial selection")
    }

    private func send(_ key: Key, at time: TimeInterval, session: Session, to host: InputHost,
                      deferReading: Bool = false) throws {
        if let scalar = key.scalar, scalar.value > 127 {
            try writeLiteral(scalar, session: session, to: host)
            return
        }
        let context = context(host)
        let candidate = composition?.isActive == true ? composition?.candidates.first : nil
        if key.isPunctuation, let scalar = key.scalar {
            var mode = PunctuationRepeatMode.disabled
            let before = host.beforeInput.map { String($0.suffix(256)) }
            // T64: both punctuation modes repeat; only pure English mode turns it off.
            if settings.punctuationRepeat && !session.englishMode {
                mode = .track
                if composition?.isActive != true, !host.hasSelection, let last = lastPunctuation,
                   last.scalar == scalar, last.before == before,
                   (0...Double(settings.punctuationRepeatMS) / 1000).contains(time - last.time),
                   last.suffix.unicodeScalars.count == last.suffix.count {
                    mode = .continued
                }
            }
            let edit = try measureEngine { try session.punctuation(key, context: context, repeatMode: mode) }
            for _ in 0..<edit.deleteBefore { host.deleteBackward() }
            apply(edit.composition, to: host, candidate: candidate, deferReading: deferReading)
            lastPunctuation = nil
            if mode != .disabled, !edit.suffix.isEmpty, !host.hasSelection,
               let after = host.beforeInput, after.hasSuffix(edit.suffix), after != before {
                lastPunctuation = (scalar, time, String(after.suffix(256)), edit.suffix)
            }
            if !edit.composition.handled { Self.fallback(key, to: host) }
        } else {
            lastPunctuation = nil
            let result = try measureEngine { try session.key(key, context: context) }
            apply(result, to: host, candidate: key.scalar == " " ? candidate : nil, deferReading: deferReading)
            if !result.handled { Self.fallback(key, to: host) }
        }
    }

    /// The host receives the candidate and the literal in one write. The proxy can reorder
    /// separate writes of the same turn, which turned as299 into 2as99.
    private func writeLiteral(_ scalar: Unicode.Scalar, session: Session, to host: InputHost) throws {
        var text = ""
        defer { if !text.isEmpty { writeCommit(text, to: host) } }
        let context = context(host)
        func commit(_ key: Key, candidate: Candidate? = nil) throws {
            let result = try measureEngine { try session.key(key, context: context) }
            advance(to: result, candidate: candidate)
            text += result.commit
            if !result.commit.isEmpty { learn(session) }
        }
        if composition?.isActive == true {
            try commit(Key(character: " "), candidate: composition?.candidates.first)
            // A partial first candidate leaves keys.
            if composition?.isActive == true { try commit(Key(.enter)) }
            discardPendingPrediction()
        }
        lastPunctuation = nil
        // Dismiss the prediction. A fullwidth choice also ends the session's English context.
        if scalar.value > 127 { composition = try session.key(Key(character: scalar), context: context) }
        else if composition?.isPredicting == true { composition = try session.key(Key(.escape), context: context) }
        text.unicodeScalars.append(scalar)
    }

    private func writeCommit(_ text: String, to host: InputHost) {
        if markedText != nil {
            // The proxy explicitly guarantees that marking replaces the old marked range.
            host.setMarkedText(text, selectedRange: NSRange(location: text.utf16.count, length: 0))
            host.unmarkText()
        } else {
            host.insertText(text)
        }
        markedText = nil
    }

    func resetSession() {
        discardPendingPrediction()
        composition = nil
        markedText = nil
        pendingReading = nil
        partialChoices.removeAll()
        lastPunctuation = nil
        lastCommitLanguage = nil
        do { try session?.clear() }
        catch { diagnostic(.session) }
    }

    fileprivate func finish(_ host: InputHost, preservingPendingReading: Bool = true) {
        if preservingPendingReading { flushPendingReading(to: host) }
        if markedText != nil { host.unmarkText() }
        resetSession()
    }

    public func flushPendingReading(to host: InputHost) {
        guard let reading = pendingReading else { return }
        pendingReading = nil
        markReading(reading, to: host)
    }

    private func markReading(_ reading: String, to host: InputHost) {
        guard reading != markedText else { return }
        host.setMarkedText(reading, selectedRange: NSRange(location: reading.utf16.count, length: 0))
        markedText = reading
    }

    private func apply(_ result: Composition, to host: InputHost, candidate: Candidate? = nil,
                       deferReading: Bool = false) {
        let previous = composition
        advance(to: result, candidate: candidate)
        if !result.commit.isEmpty {
            writeCommit(result.commit, to: host)
            if let session { learn(session) }
        }
        if result.isActive {
            // Paging and filtering candidates should not move the host caret or rewrite the reading.
            guard previous?.selected != result.selected || previous?.remaining != result.remaining else { return }
            let reading = inlineReading(result)
            if deferReading {
                pendingReading = reading == markedText ? nil : reading
            } else {
                pendingReading = nil
                markReading(reading, to: host)
            }
        } else {
            pendingReading = nil
            if markedText != nil {
                host.setMarkedText("", selectedRange: NSRange(location: 0, length: 0))
                host.unmarkText()
                markedText = nil
            }
        }
    }

    private func advance(to result: Composition, candidate: Candidate?) {
        let previous = composition
        composition = result
        if !result.isActive {
            partialChoices.removeAll()
        } else if let previous, result.selected != previous.selected {
            if let candidate {
                partialChoices.append(PartialChoice(candidate: candidate, page: previous.page.index,
                                                    filter: previous.forcedLanguage))
            } else {
                _ = partialChoices.popLast()
            }
        }
        if !result.commit.isEmpty {
            // A queued reading that has never reached the host needs no replacement.
            pendingReading = nil
            if let candidate { lastCommitLanguage = candidate.language }
            didCommit = true
        }
    }

    private func learn(_ session: Session) {
        let started = ProcessInfo.processInfo.systemUptime
        do { hasPendingPrediction = try session.acceptCommit() }
        catch { diagnostic(.session) }
        lastLearningTime += ProcessInfo.processInfo.systemUptime - started
    }

    private func inlineReading(_ result: Composition) -> String {
        var remaining = result.remaining
        if settings.scheme == "quanpin" {
            let reading = result.displayReading.dropFirst(result.selected.count)
            let syllables = reading.split(whereSeparator: \.isWhitespace)
            // Suggestions may expand a shorthand or correct a typo. Mark the letters the
            // user actually typed and only borrow syllable boundaries that align with them.
            if syllables.joined().hasPrefix(remaining) {
                var count = remaining.count
                var typedSyllables: [String] = []
                for syllable in syllables {
                    guard count > 0 else { break }
                    let typed = syllable.prefix(count)
                    count -= typed.count
                    typedSyllables.append(String(typed))
                }
                remaining = typedSyllables.joined(separator: " ")
            }
        }
        return result.selected.isEmpty ? remaining : result.selected + " " + remaining
    }

    private static func fallback(_ key: Key, to host: InputHost) {
        switch key.kind {
        case .character:
            if let scalar = key.scalar { host.insertText(String(scalar)) }
        case .enter: host.insertText("\n")
        case .backspace: host.deleteBackward()
        default: break
        }
    }

}

/// Buffers actions, including panel digits and Shift-produced keys, in tap order.
public final class StartupInput {
    public private(set) var typing: Typing?
    private var pending: [InputAction] = []

    public init() {}

    public func send(_ action: InputAction, to host: InputHost, deferReading: Bool = false,
                     deferPrediction: Bool = false) {
        if let typing { typing.send(action, to: host, deferReading: deferReading, deferPrediction: deferPrediction) }
        else { pending.append(action) }
    }

    public func ready(_ loaded: Typing, host: InputHost) {
        typing = loaded
        for action in pending { loaded.send(action, to: host) }
        pending.removeAll()
    }

    public func finish(host: InputHost, preservingPendingReading: Bool = true) {
        if let typing { typing.finish(host, preservingPendingReading: preservingPendingReading) }
        else {
            for action in pending { Typing.sendVerbatim(action, to: host) }
            pending.removeAll()
        }
    }

    func detach() {
        typing = nil
        pending.removeAll()
    }
}
