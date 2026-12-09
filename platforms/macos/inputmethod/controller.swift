import AppKit
import Carbon
import FusionKit
import InputMethodKit
import os

@objc(FusionInputController)
final class FusionInputController: IMKInputController {
    private static let defaultRange = NSRange(location: NSNotFound, length: NSNotFound)

    private var session: Session?
    private var composition: Composition?
    private var reportedMark = false
    private var lastSelection: NSRange?
    private var settingsRevision = -1
    private(set) var panel: CandidatePanel?
    private(set) var statusHintPanel: CandidatePanel?
    var makePanel: () -> CandidatePanel = { CandidatePanel() }
    var secureInputEnabled: () -> Bool = IsSecureEventInputEnabled
    private var shiftTap = ShiftTap()
    private var punctuationRepeat = PunctuationRepeatTracker()
    var menuCommands: [MenuCommand] = []

    override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        shiftTap.cancel()
        resetSession()
        guard let runtime = InputMethodRuntime.shared else { return }
        runtime.activeController = self
        showGuideHintIfDue(runtime, client: (sender as? IMKTextInput) ?? client())
    }

    override func deactivateServer(_ sender: Any!) {
        shiftTap.cancel()
        finish(client: (sender as? IMKTextInput) ?? client())
        maintainMemoryOnDeactivate()
        super.deactivateServer(sender)
    }

    override func commitComposition(_ sender: Any!) {
        let runtime = InputMethodRuntime.shared
        runtime?.beginEditing()
        defer { runtime?.endEditing() }
        finish(client: (sender as? IMKTextInput) ?? client())
    }

    override func inputControllerWillClose() {
        shiftTap.cancel()
        finish(client: client())
        session = nil
        maintainMemoryOnDeactivate()
        super.inputControllerWillClose()
    }

    private func maintainMemoryOnDeactivate() {
        guard let runtime = InputMethodRuntime.shared else { return }
        if runtime.activeController === self { runtime.activeController = nil }
        runtime.maintainMemoryAtBoundary()
    }

    override func menu() -> NSMenu! { makeMenu() }

    override func hidePalettes() {
        statusHintPanel?.hide()
        if composition?.isPredicting == true {
            resetSession()
        } else {
            panel?.hide()
        }
        super.hidePalettes()
    }

    override func recognizedEvents(_ sender: Any!) -> Int {
        Int(NSEvent.EventTypeMask([.keyDown, .flagsChanged, .leftMouseDown, .rightMouseDown, .otherMouseDown]).rawValue)
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let event, let client = sender as? IMKTextInput,
              let runtime = InputMethodRuntime.shared else { return false }
        guard !secureInputEnabled() else {
            // Secure input normally bypasses IMK. If a key arrives, pass it
            // through without reading the document or feeding the learner.
            shiftTap.cancel()
            resetSession()
            return false
        }

        runtime.beginEditing()
        defer { runtime.endEditing() }
        switch event.type {
        case .leftMouseDown, .rightMouseDown, .otherMouseDown:
            shiftTap.cancel()
            finish(client: client)
            return false
        case .keyDown:
            shiftTap.cancel()
            if statusHintPanel?.displayedHint != .unsaved { statusHintPanel?.hide() }
        case .flagsChanged:
            break
        default:
            return false
        }
        defer { syncMemoryStatus(runtime, client: client) }

        var selection = prepare(client: client)
        runtime.reloadSettings()
        do {
            let session = try getSession(runtime)
            let hadCurrentSettings = settingsRevision == runtime.revision
            try refreshSettings(runtime, client: client)
            if event.type == .flagsChanged {
                handleModifier(event, client: client, runtime: runtime)
                return false
            }
            guard !session.englishMode else { return false }
            guard let key = Key(event: event) else {
                finish(client: client)
                return false
            }
            if key.deleteLearningSlot != nil, panel?.hasVisibleCandidates != true { return false }
            if event.modifierFlags.contains(.capsLock), key.isLetter {
                finish(client: client)
                return false
            }
            let action = panel?.action(for: key) ?? .session(
                composition?.isActive == true ? key.angleBracketPagingKey : key, subpage: 0
            )
            let sessionKey: Key
            let subpage: Int
            switch action {
            case let .session(translated, index):
                sessionKey = translated
                subpage = index
                if !sessionKey.isPunctuation { punctuationRepeat.clear() }
            case let .showSubpage(index):
                punctuationRepeat.clear()
                if let composition {
                    showCandidates(composition, client: client, runtime: runtime, subpage: index)
                }
                return true
            case .ignore:
                punctuationRepeat.clear()
                return true
            }
            if !hadCurrentSettings { selection = validSelection(client) }
            let context = context(client: client, selection: selection)
            if sessionKey.isPunctuation, let scalar = sessionKey.scalar {
                let stroke = PunctuationStroke(keyCode: event.keyCode, scalar: scalar, time: event.timestamp,
                                               mouseClicks: Self.mouseClicks, isRepeat: event.isARepeat)
                return try handlePunctuation(sessionKey, stroke: stroke, session: session, context: context,
                                             selection: selection, client: client, runtime: runtime)
            }

            let result = try session.key(sessionKey, context: context)
            if result.punctuation != runtime.settings.punctuation {
                var updated = runtime.settings
                updated.punctuation = result.punctuation
                runtime.save(updated)
                settingsRevision = runtime.revision
            }
            if result.handled || composition?.isPredicting == true {
                apply(result, client: client, runtime: runtime, subpage: subpage)
            } else if inputMayMoveCursor(key) {
                finish(client: client)
            }
            return result.handled
        } catch {
            recover(client: client)
            return false
        }
    }

    func refreshSettings(_ runtime: InputMethodRuntime, client: IMKTextInput) throws {
        guard settingsRevision != runtime.revision, let session, !secureInputEnabled() else { return }
        // A settings reload is not a keystroke: leave a pending Shift tap alone.
        punctuationRepeat.clear()
        if session.englishMode != runtime.settings.englishMode {
            apply(try session.setEnglishMode(runtime.settings.englishMode), client: client, runtime: runtime)
        } else if let composition, composition.isActive || composition.isPredicting {
            let result = try session.refresh(context: context(client: client, selection: validSelection(client)))
            apply(result, client: client, runtime: runtime)
        }
        settingsRevision = runtime.revision
    }

    func menuSettingsChanged(_ runtime: InputMethodRuntime, client: IMKTextInput?) {
        guard let client else { return }
        defer { syncMemoryStatus(runtime, client: client) }
        do { try refreshSettings(runtime, client: client) }
        catch { recover(client: client) }
    }

    func toggleEnglishMode(_ runtime: InputMethodRuntime, client: IMKTextInput?) {
        guard !secureInputEnabled() else { return }
        var settings = runtime.settings
        settings.englishMode.toggle()
        runtime.save(settings)
        guard let client, runtime.settings.englishMode == settings.englishMode else { return }
        defer { syncMemoryStatus(runtime, client: client) }
        do {
            _ = prepare(client: client)
            _ = try getSession(runtime)
            try refreshSettings(runtime, client: client)
            if panel == nil { panel = makePanel() }
            panel?.showModeHint(settings.englishMode ? .english : .fusion, size: settings.candidateSize,
                                caret: caretRect(client), clientLevel: Int(client.windowLevel()))
        } catch { recover(client: client) }
    }

    func showPrivacyHint(_ runtime: InputMethodRuntime, client: IMKTextInput?) {
        guard let client, !secureInputEnabled() else { return }
        showStatusHint(runtime.settings.incognito ? .incognito : .memory, runtime: runtime, client: client)
    }

    /// M27: after a fresh install, point at the 使用指南 once, beside the
    /// caret. Never in a password field or in incognito mode: the hint then
    /// waits for a later activation. Any key hides it.
    func showGuideHintIfDue(_ runtime: InputMethodRuntime, client: IMKTextInput?) {
        guard let client, runtime.guideHintPending, !secureInputEnabled() else { return }
        runtime.reloadSettings()
        guard !runtime.settings.incognito else { return }
        showStatusHint(.guide, runtime: runtime, client: client)
        if statusHintPanel?.displayedHint == .guide { runtime.markGuideHintShown() }
    }

    func syncMemoryStatus(_ runtime: InputMethodRuntime, client: IMKTextInput?) {
        guard let client, !secureInputEnabled() else { return }
        let warning = runtime.memoryStatus?.lastError != nil
        if let layout = panel?.visibleLayout, layout.memoryWarning != warning, let composition {
            showCandidates(composition, client: client, runtime: runtime, subpage: layout.subpage)
        }
        if runtime.takeMemoryWarning() {
            showStatusHint(.unsaved, runtime: runtime, client: client)
        } else if !warning, statusHintPanel?.displayedHint == .unsaved {
            statusHintPanel?.hide()
        }
    }

    private func showStatusHint(_ hint: ModeHint, runtime: InputMethodRuntime, client: IMKTextInput) {
        if statusHintPanel == nil { statusHintPanel = makePanel() }
        let anchor = panel.flatMap { $0.hasVisibleCandidates ? $0.frame : nil } ?? caretRect(client)
        statusHintPanel?.showModeHint(hint, size: runtime.settings.candidateSize, caret: anchor,
                                      clientLevel: Int(client.windowLevel()))
    }

    private static var mouseClicks: UInt32 {
        [.leftMouseDown, .rightMouseDown, .otherMouseDown].reduce(0) { count, type in
            count &+ CGEventSource.counterForEventType(.combinedSessionState, eventType: type)
        }
    }

    private static let shiftLog = Logger(subsystem: "io.github.timqian1998.fusionime", category: "shift")

    private func handleModifier(_ event: NSEvent, client: IMKTextInput, runtime: InputMethodRuntime) {
        let side: ShiftSide
        let ownMask: UInt
        let otherMask: UInt
        // Device-dependent left and right Shift bits from IOLLEvent.h.
        switch Int(event.keyCode) {
        case kVK_Shift: (side, ownMask, otherMask) = (.left, 0x02, 0x04)
        case kVK_RightShift: (side, ownMask, otherMask) = (.right, 0x04, 0x02)
        default:
            shiftTap.cancel()
            return
        }
        let flags = event.modifierFlags
        let deviceShift = flags.rawValue & (ownMask | otherMask)
        let down = deviceShift == 0 ? flags.contains(.shift) : deviceShift & ownMask != 0
        let chord = deviceShift & otherMask != 0 || !flags.intersection([.control, .option, .command, .function]).isEmpty
        let interruptions = Self.mouseClicks &+ CGEventSource.counterForEventType(.combinedSessionState, eventType: .keyDown)
        let toggled = shiftTap.change(side: side, down: down, otherModifier: chord, time: event.timestamp,
                                      interruptions: interruptions, setting: runtime.settings.shiftToggle)
        // Debug level: not stored, visible only with `log stream --level debug`.
        // Records no text, only how the Shift event was judged.
        let sideName = side == .left ? "L" : "R"
        let time = event.timestamp
        Self.shiftLog.debug(
            "shift side=\(sideName, privacy: .public) down=\(down, privacy: .public) chord=\(chord, privacy: .public) flags=\(flags.rawValue, format: .hex, privacy: .public) t=\(time, format: .fixed(precision: 3), privacy: .public) interruptions=\(interruptions, privacy: .public) toggled=\(toggled, privacy: .public)"
        )
        if toggled { toggleEnglishMode(runtime, client: client) }
    }

    private func handlePunctuation(_ key: Key, stroke: PunctuationStroke, session: Session, context: InputContext,
                                   selection: NSRange?, client: IMKTextInput, runtime: InputMethodRuntime) throws -> Bool {
        let active = composition?.isActive == true
        let before = active ? nil : cursor(selection: selection, before: context.before)
        let mode = punctuationRepeat.mode(for: stroke, cursor: before, settings: runtime.settings)
        let displayedFirst = composition.flatMap { composition in
            panel?.displayedFirstIndex.map { (index: $0, composition: composition) }
        }
        let edit = try session.punctuation(key, context: context, repeatMode: mode, displayedFirst: displayedFirst)
        let result = edit.composition
        guard result.handled else {
            if composition?.isPredicting == true { apply(result, client: client, runtime: runtime) }
            punctuationRepeat.clear()
            return false
        }
        var expectedEnd: Int?
        if edit.deleteBefore > 0 {
            expectedEnd = punctuationRepeat.replace(result.commit, deleteBefore: edit.deleteBefore, cursor: readCursor(client)) {
                client.insertText($0, replacementRange: $1 ?? Self.defaultRange)
            } readCursor: {
                self.readCursor(client)
            }
            lastSelection = validSelection(client)
        } else {
            let start = active ? markedRange(client)?.location : selection?.location
            expectedEnd = start.map { $0 + result.commit.utf16.count }
            apply(result, client: client, runtime: runtime)
        }
        let after = edit.suffix.isEmpty || expectedEnd == nil ? nil : readCursor(client)
        punctuationRepeat.record(stroke, cursor: after, suffix: edit.suffix, expectedEnd: expectedEnd)
        return true
    }

    private func getSession(_ runtime: InputMethodRuntime) throws -> Session {
        if let session { return session }
        do {
            let created = try runtime.makeSession()
            session = created
            settingsRevision = -1
            return created
        } catch {
            InputMethodRuntime.log(.sessionCreate)
            throw error
        }
    }

    private func prepare(client: IMKTextInput) -> NSRange? {
        // IMK gives each client its own controller and brackets focus changes
        // with activateServer / deactivateServer, which already reset the
        // session. Don't compare uniqueClientIdentifierString() here: on
        // macOS 26 it returns a fresh UUID on every call, so a per-key check
        // cleared the composition after each letter (M13). Focus moving inside
        // one client is caught by the selection checks below.
        let selection = validSelection(client)
        if composition?.isActive == true {
            let mark = markedRange(client)
            if let selection, let lastSelection, selection != lastSelection,
               mark.map({ selection.location != NSMaxRange($0) || selection.length != 0 }) ?? true {
                finish(client: client)
                return validSelection(client)
            }
            if reportedMark && mark == nil {
                // The host has already removed the marked range.
                resetSession()
            }
        } else if selection != lastSelection,
                  composition?.isPredicting == true || (selection != nil && lastSelection != nil) {
            resetSession()
        }
        lastSelection = selection
        return selection
    }

    private func cursor(selection: NSRange?, before: String?) -> PunctuationCursor? {
        guard let selection, selection.length == 0, let before else { return nil }
        return PunctuationCursor(location: selection.location, before: before)
    }

    private func readCursor(_ client: IMKTextInput) -> PunctuationCursor? {
        let selection = validSelection(client)
        return cursor(selection: selection, before: context(client: client, selection: selection).before)
    }

    private func validSelection(_ client: IMKTextInput) -> NSRange? {
        let range = client.selectedRange()
        guard range.location >= 0, range.location != NSNotFound,
              range.length >= 0, range.length < NSNotFound - range.location else { return nil }
        return range
    }

    private func markedRange(_ client: IMKTextInput) -> NSRange? {
        let range = client.markedRange()
        guard range.location >= 0, range.location != NSNotFound,
              range.length > 0, range.length < NSNotFound - range.location else { return nil }
        return range
    }

    private func context(client: IMKTextInput, selection: NSRange?) -> InputContext {
        let mark = composition?.isActive == true ? markedRange(client) : nil
        // With an active mark and no reported start, the selection may be
        // inside the inline text. In that case don't feed it back as context.
        let end = mark?.location ?? (composition?.isActive == true ? nil : selection?.location)
        guard let end else { return InputContext(allowLearning: true) }
        let count = min(end, 256)
        guard count > 0 else { return InputContext(before: "", allowLearning: true) }
        let range = NSRange(location: end - count, length: count)
        let text = client.attributedSubstring(from: range)
        return InputContext(before: text.flatMap { $0.length == count ? $0.string : nil }, allowLearning: true)
    }

    private func apply(_ result: Composition, client: IMKTextInput, runtime: InputMethodRuntime, subpage: Int = 0) {
        let old = composition
        composition = result
        if !result.commit.isEmpty {
            let replacement = old?.isActive == true ? markedRange(client) ?? Self.defaultRange : Self.defaultRange
            client.insertText(result.commit, replacementRange: replacement)
            reportedMark = false
            panel?.endComposition()
        } else if old?.isPredicting == true && result.isActive {
            panel?.endComposition()
        }
        if result.isPredicting {
            showCandidates(result, client: client, runtime: runtime, subpage: 0)
        } else if result.isActive {
            if old?.selected != result.selected || old?.remaining != result.remaining {
                let text = NSMutableAttributedString()
                let segments: [(String, NSUnderlineStyle)] = [(result.selected, .thick), (result.remaining, .single)]
                for (index, segment) in segments.enumerated() where !segment.0.isEmpty {
                    text.append(NSAttributedString(string: segment.0, attributes: [
                        .underlineStyle: segment.1.rawValue, .markedClauseSegment: index,
                    ]))
                }
                client.setMarkedText(
                    text, selectionRange: NSRange(location: text.length, length: 0),
                    replacementRange: Self.defaultRange
                )
                reportedMark = markedRange(client) != nil
            }
            showCandidates(result, client: client, runtime: runtime, subpage: subpage)
        } else {
            if result.commit.isEmpty && old?.isActive == true {
                client.setMarkedText("", selectionRange: NSRange(location: 0, length: 0), replacementRange: Self.defaultRange)
            }
            reportedMark = false
            panel?.endComposition()
        }
        lastSelection = validSelection(client)
    }

    private func caretRect(_ client: IMKTextInput) -> CGRect {
        var caret = NSRect.zero
        // Index 0 refers to the current selection when there is no marked text.
        _ = client.attributes(forCharacterIndex: 0, lineHeightRectangle: &caret)
        return caret
    }

    private func showCandidates(_ result: Composition, client: IMKTextInput, runtime: InputMethodRuntime, subpage: Int) {
        if panel == nil { panel = makePanel() }
        panel?.show(composition: result, size: runtime.settings.candidateSize,
                    notesPossible: runtime.settings.candidateNotesPossible, incognito: runtime.settings.incognito,
                    memoryWarning: runtime.memoryStatus?.lastError != nil, caret: caretRect(client),
                    clientLevel: Int(client.windowLevel()), subpage: subpage) { [weak self] index in
            guard let self, let client = self.client() else { return }
            self.selectCandidate(index, client: client)
        }
    }

    func selectCandidate(_ index: Int, client: IMKTextInput) {
        guard let session, let runtime = InputMethodRuntime.shared else { return }
        guard !secureInputEnabled() else {
            resetSession()
            return
        }
        runtime.beginEditing()
        defer { runtime.endEditing() }
        shiftTap.cancel()
        punctuationRepeat.clear()
        let selection = prepare(client: client)
        guard let composition, composition.isActive || composition.isPredicting else { return }
        defer { syncMemoryStatus(runtime, client: client) }
        do {
            if composition.isPredicting {
                runtime.reloadSettings()
                try refreshSettings(runtime, client: client)
                guard self.composition?.isPredicting == true else { return }
            }
            let result = try session.select(index, context: context(client: client, selection: selection))
            apply(result, client: client, runtime: runtime)
        } catch { recover(client: client) }
    }

    private func finish(client: IMKTextInput?) {
        guard let active = composition, active.isActive, let client, !secureInputEnabled() else {
            resetSession()
            return
        }
        let mark = markedRange(client)
        var raw = active.remaining
        if !active.selected.isEmpty {
            // M01 refresh restores the original keys of a partially selected prefix.
            do {
                raw = try session?.refresh(context: InputContext()).remaining ?? active.selected + raw
            } catch {
                InputMethodRuntime.log(.sessionUpdate)
                raw = active.selected + raw
            }
        }
        let shouldReplace = mark != nil || !reportedMark
        resetSession()
        if shouldReplace {
            client.insertText(raw, replacementRange: mark ?? Self.defaultRange)
        }
        lastSelection = validSelection(client)
    }

    private func resetSession() {
        // Only real input (another key, a click, focus moving) cancels a
        // Shift tap; resetting the session for other reasons must not (M13).
        punctuationRepeat.clear()
        composition = nil
        reportedMark = false
        lastSelection = nil
        panel?.endComposition()
        statusHintPanel?.endComposition()
        do { try session?.clear() }
        catch {
            InputMethodRuntime.log(.sessionUpdate)
            session = nil
        }
    }

    private func recover(client: IMKTextInput) {
        InputMethodRuntime.log(.sessionUpdate)
        finish(client: client)
    }

    private func inputMayMoveCursor(_ key: Key) -> Bool {
        if !key.modifiers.intersection([.command, .option, .control]).isEmpty { return true }
        switch key.kind {
        case .left, .right, .up, .down, .pageUp, .pageDown, .tab: return true
        default: return false
        }
    }
}

extension Key {
    init?(event: NSEvent) {
        var modifiers: KeyModifiers = []
        if event.modifierFlags.contains(.shift) { modifiers.insert(.shift) }
        if event.modifierFlags.contains(.control) { modifiers.insert(.control) }
        if event.modifierFlags.contains(.option) { modifiers.insert(.option) }
        if event.modifierFlags.contains(.command) { modifiers.insert(.command) }
        if event.isARepeat { modifiers.insert(.repeating) }
        if modifiers.subtracting(.repeating) == [.control, .shift] {
            guard let index = Self.numberRow.firstIndex(of: Int(event.keyCode)),
                  let digit = Unicode.Scalar(49 + index) else { return nil }
            self.init(character: digit, modifiers: modifiers)
            return
        }
        self.init(characters: event.characters, ignoringModifiers: event.charactersIgnoringModifiers, modifiers: modifiers)
    }

    private static let numberRow = [kVK_ANSI_1, kVK_ANSI_2, kVK_ANSI_3, kVK_ANSI_4, kVK_ANSI_5,
                                    kVK_ANSI_6, kVK_ANSI_7, kVK_ANSI_8, kVK_ANSI_9]
}
