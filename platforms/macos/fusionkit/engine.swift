import CFusionIME
import Foundation

public struct EngineError: Error {
    public let status: Int32
}

private func check(_ status: fusion_ime_status) throws {
    guard status == FUSION_IME_OK else { throw EngineError(status: status) }
}

private func withUTF8<T>(_ string: String, _ body: (fusion_ime_utf8) throws -> T) rethrows -> T {
    var string = string
    return try string.withUTF8 { bytes in
        try body(fusion_ime_utf8(data: bytes.baseAddress, len: bytes.count))
    }
}

private func copy(_ view: fusion_ime_utf8) -> String {
    guard let data = view.data else { return "" }
    return String(decoding: UnsafeBufferPointer(start: data, count: view.len), as: UTF8.self)
}

extension Settings {
    func withABI<T>(_ body: (UnsafePointer<fusion_ime_settings>) throws -> T) throws -> T {
        var settings = fusion_ime_settings()
        try check(fusion_ime_settings_default(UInt32(MemoryLayout<fusion_ime_settings>.size), &settings))
        settings.fuzzy_pairs = Self.fuzzyGroups.enumerated().reduce(0) { mask, group in
            fuzzy.contains(group.element) ? mask | (1 << group.offset) : mask
        }
        if auxiliary {
            settings.pinyin_flags |= UInt32(fusion_swift_enable_auxiliary)
            if auxiliaryScheme == .xiaohe { settings.pinyin_flags |= UInt32(fusion_swift_auxiliary_xiaohe) }
        }
        if showsShapeCodes { settings.pinyin_flags |= UInt32(fusion_swift_show_shape_codes) }
        if !autocorrect { settings.pinyin_flags &= ~UInt32(fusion_swift_enable_autocorrect) }
        // Keep the ABI default for long-word prediction during composition.
        if predictAfterCommit { settings.prediction_flags |= UInt32(fusion_swift_predict_after_commit) }
        if !english { settings.languages &= ~UInt32(fusion_swift_enable_english) }
        if !japanese { settings.languages &= ~UInt32(fusion_swift_enable_japanese) }
        settings.punctuation_mode = UInt32(punctuation == .alwaysFullwidth
            ? FUSION_IME_PUNCT_ALWAYS_FULLWIDTH : FUSION_IME_PUNCT_FOLLOW_LANGUAGE)
        // The ABI default leaves minus and equal off, so set every group.
        settings.paging_flags = (pagingArrows ? UInt32(fusion_swift_paging_arrows) : 0)
            | (pagingMinusEqual ? UInt32(fusion_swift_paging_minus_equal) : 0)
            | (pagingBrackets ? UInt32(fusion_swift_paging_brackets) : 0)
        return try withUTF8(scheme == "quanpin" ? "" : scheme) { scheme in
            settings.input_mode = UInt32(scheme.len == 0 ? FUSION_IME_INPUT_FULL_PINYIN : FUSION_IME_INPUT_SHUANGPIN)
            settings.shuangpin_scheme = scheme
            return try withUnsafePointer(to: &settings, body)
        }
    }
}

/// Use the engine and all of its sessions serially on the same executor.
public final class Engine {
    fileprivate let handle: fusion_ime_engine
    fileprivate private(set) var showsShapeCodes: Bool

    public init(settings: Settings = Settings()) throws {
        var handle: fusion_ime_engine = 0
        try settings.withABI { try check(fusion_ime_engine_create($0, &handle)) }
        self.handle = handle
        showsShapeCodes = settings.showsShapeCodes
        if settings.incognito { try check(fusion_ime_engine_set_incognito(handle, 1)) }
    }

    deinit { _ = fusion_ime_engine_destroy(handle) }

    public static var version: String {
        var version = fusion_ime_utf8()
        return fusion_ime_version_utf8(&version) == FUSION_IME_OK ? copy(version) : ""
    }

    public func attachDictionaries(at url: URL) throws {
        try withUTF8(url.path) { try check(fusion_ime_engine_attach_directory(handle, $0)) }
    }

    public func update(_ settings: Settings) throws {
        try settings.withABI { try check(fusion_ime_engine_update_settings(handle, $0)) }
        showsShapeCodes = settings.showsShapeCodes
        try check(fusion_ime_engine_set_incognito(handle, settings.incognito ? 1 : 0))
    }

    public func loadAuxiliary(at url: URL?) throws {
        try withUTF8(url?.path ?? "") { try check(fusion_ime_engine_load_aux(handle, $0)) }
    }

    public func auxiliarySource() throws -> AuxiliarySource {
        var source: fusion_ime_aux_source = 0
        try check(fusion_ime_engine_aux_source(handle, &source))
        switch source {
        case UInt32(FUSION_IME_AUX_OFF): return .off
        case UInt32(FUSION_IME_AUX_RADICAL): return .radical
        case UInt32(FUSION_IME_AUX_XIAOHE): return .xiaohe
        case UInt32(FUSION_IME_AUX_RADICAL_FALLBACK): return .radicalFallback
        default: throw EngineError(status: FUSION_IME_INVALID_ARGUMENT)
        }
    }

    public func importAuxiliary(from source: URL, to destination: URL) throws -> AuxiliaryImportReport {
        var report = fusion_ime_aux_import_report()
        try withUTF8(source.path) { source in
            try withUTF8(destination.path) { destination in
                try check(fusion_ime_engine_import_aux_report(handle, source, destination, &report))
            }
        }
        return AuxiliaryImportReport(report)
    }

    public func setMemoryFile(_ url: URL?) throws {
        try withUTF8(url?.path ?? "") { try check(fusion_ime_engine_set_memory_file(handle, $0)) }
    }

    /// Run due maintenance between edits. Returns true if a snapshot was published.
    public func maintainMemory() throws -> Bool {
        var compacted: UInt8 = 0
        try check(fusion_ime_engine_maintain_memory(handle, &compacted))
        return compacted != 0
    }

    public func exportMemory(to url: URL) throws {
        try withUTF8(url.path) { try check(fusion_ime_engine_export_memory(handle, $0)) }
    }

    public func importMemory(from url: URL) throws {
        try withUTF8(url.path) { try check(fusion_ime_engine_import_memory(handle, $0)) }
    }

    public func importMemoryReport(from url: URL) throws -> MemoryImportReport {
        var report = fusion_ime_memory_import_report()
        try withUTF8(url.path) { try check(fusion_ime_engine_import_memory_report(handle, $0, &report)) }
        return MemoryImportReport(added: report.added, merged: report.merged, skipped: report.skipped,
                                  firstIssue: MemoryIssue(report.first_issue), error: MemoryIssue(report.error))
    }

    public func exportMemoryReport(to url: URL) throws -> MemoryExportReport {
        var report = fusion_ime_memory_export_report()
        try withUTF8(url.path) { try check(fusion_ime_engine_export_memory_report(handle, $0, &report)) }
        return MemoryExportReport(written: report.written, error: MemoryIssue(report.error))
    }

    public func memoryStatus() throws -> MemoryStatus {
        var status = fusion_ime_memory_status()
        try check(fusion_ime_engine_memory_status(handle, &status))
        return MemoryStatus(entries: status.entries, unixMilliseconds: status.unix_milliseconds,
                            lastError: MemoryIssue(status.last_error), consecutiveFailures: status.consecutive_failures,
                            fileAttached: status.file_attached != 0, incognito: status.incognito != 0)
    }

    public func retryMemory() throws -> MemoryIssue? {
        var issue = fusion_ime_memory_issue()
        try check(fusion_ime_engine_retry_memory(handle, &issue))
        return MemoryIssue(issue)
    }

    public func clearMemory() throws {
        try check(fusion_ime_engine_clear_memory(handle))
    }

    public func makeSession(afterEvent: ((Session) -> Void)? = nil) throws -> Session {
        try Session(engine: self, stagedCommits: false, afterEvent: afterEvent)
    }

    public func makeStagedCommitSession() throws -> Session {
        try Session(engine: self, stagedCommits: true, afterEvent: nil)
    }

    /// Whether the key ends the reading `keys` and commits punctuation, rather than joining it.
    public func commitsPunctuation(_ scalar: Unicode.Scalar, keys: String) throws -> Bool {
        var action: fusion_ime_composition_action = 0
        try withUTF8(keys) { try check(fusion_ime_engine_composition_action(handle, scalar.value, $0, &action)) }
        return action == FUSION_IME_ACTION_PUNCTUATION
    }

    /// What one press of a punctuation key commits. `last` is the language of the last commit and
    /// `candidate` that of the candidate the key commits first; `.auto` means none.
    public func punctuation(_ scalar: Unicode.Scalar, before: String?,
                            last: Language = .auto, candidate: Language = .auto) throws -> String {
        var result = fusion_ime_punctuation()
        let context = InputContext(before: before)
        try withUTF8(before ?? "") {
            try check(fusion_ime_engine_punctuate(handle, scalar.value, $0, last.rawValue, candidate.rawValue,
                                                  context.flags, &result))
        }
        return withUnsafeBytes(of: result.text) { String(decoding: $0.prefix(Int(result.text_len)), as: UTF8.self) }
    }
}

public struct InputContext {
    public var before: String?
    public var allowLearning: Bool

    public init(before: String? = nil, allowLearning: Bool = false) {
        self.before = before
        self.allowLearning = allowLearning
    }

    private static let noContext: UInt32 = 1 << 0
    private static let learn: UInt32 = 1 << 1

    fileprivate var flags: UInt32 {
        (before == nil ? Self.noContext : 0) | (allowLearning ? Self.learn : 0)
    }

    fileprivate var refreshFlags: UInt32 { flags & Self.noContext }
}

public enum PagingDirection {
    case previous, next
}

public final class Session {
    private let engine: Engine
    private let handle: fusion_ime_session
    private let afterEvent: ((Session) -> Void)?
    public private(set) var englishMode = false

    fileprivate init(engine: Engine, stagedCommits: Bool, afterEvent: ((Session) -> Void)?) throws {
        var handle: fusion_ime_session = 0
        try check(stagedCommits ? fusion_ime_session_create_staged(engine.handle, &handle)
                  : fusion_ime_session_create(engine.handle, &handle))
        self.engine = engine
        self.handle = handle
        self.afterEvent = afterEvent
    }

    deinit { _ = fusion_ime_session_destroy(handle) }

    /// Record feedback after insertion. Returns whether there is a prediction to publish.
    public func acceptCommit() throws -> Bool {
        var pending: UInt8 = 0
        try check(fusion_ime_session_accept_commit(handle, &pending))
        return pending != 0
    }

    public func publishPrediction() throws -> Composition {
        try snapshot { try check(fusion_ime_session_publish_prediction(handle, $0)) }
    }

    public func key(_ key: Key, context: InputContext = InputContext()) throws -> Composition {
        try snapshot { view in
            try withUTF8(context.before ?? "") {
                try check(fusion_ime_session_key(handle, key.abi, $0, context.flags, view))
            }
        }
    }

    /// Whether a key pages in the current composition. Changes nothing. Pass
    /// true for `hostHasPrevious` when an earlier display page can be shown,
    /// so that minus goes back before it can be a Japanese long vowel.
    public func pagingDirection(for key: Key, hostHasPrevious: Bool) throws -> PagingDirection? {
        var direction: fusion_ime_paging_direction = 0
        try check(fusion_ime_session_paging_direction(handle, key.abi, hostHasPrevious ? 1 : 0, &direction))
        switch direction {
        case UInt32(FUSION_IME_PAGING_PREVIOUS): return .previous
        case UInt32(FUSION_IME_PAGING_NEXT): return .next
        default: return nil
        }
    }

    public func setEnglishMode(_ enabled: Bool) throws -> Composition {
        let result = try snapshot { view in
            try check(fusion_ime_session_set_english_mode(handle, enabled ? 1 : 0, view))
        }
        englishMode = enabled
        return result
    }

    public func punctuation(
        _ key: Key, context: InputContext, repeatMode: PunctuationRepeatMode,
        displayedFirst: (index: Int, composition: Composition)? = nil
    ) throws -> PunctuationEdit {
        guard !englishMode, key.isPunctuation, let scalar = key.scalar,
              let (index, composition) = displayedFirst, index > 0,
              composition.candidates.indices.contains(index),
              try engine.commitsPunctuation(scalar, keys: composition.remaining) else {
            return try punctuationKey(key, context: context, repeatMode: repeatMode)
        }

        let candidate = composition.candidates[index]
        let comma = try engine.punctuation(",", before: context.before, candidate: candidate.language)
        let anchor = comma == "," ? "word" : "字"
        let selection = try select(index, context: context)
        var prefix = selection.commit
        if selection.isActive {
            // A punctuation commit keeps any unconverted keys after a partial selection.
            prefix = try self.key(Key(.enter), context: context).commit
        }

        // The session takes a candidate index and punctuation in separate calls.
        // Start its repeat cycle using the sentence style chosen by the engine.
        var punctuationContext = context
        if scalar == "\"" || scalar == "'" {
            // A sentence boundary keeps the original paragraph's quote pairing.
            punctuationContext.before = context.before.map { $0 + "! " + anchor } ?? (selection.isActive ? anchor : nil)
        } else {
            punctuationContext.before = anchor
        }
        let edit = try punctuationKey(key, context: punctuationContext, repeatMode: repeatMode)
        let view = edit.composition
        return PunctuationEdit(
            composition: Composition(
                handled: true, commit: prefix + (view.handled ? view.commit : String(scalar)),
                selected: view.selected, remaining: view.remaining, candidates: view.candidates,
                page: view.page, forcedLanguage: view.forcedLanguage, punctuation: view.punctuation,
                isPredicting: view.isPredicting, isCompositionFull: view.isCompositionFull
            ),
            deleteBefore: edit.deleteBefore, suffix: edit.suffix
        )
    }

    private func punctuationKey(
        _ key: Key, context: InputContext, repeatMode: PunctuationRepeatMode
    ) throws -> PunctuationEdit {
        defer { afterEvent?(self) }
        var edit = fusion_ime_session_edit()
        try withUTF8(context.before ?? "") {
            try check(fusion_ime_session_key_with_punctuation(handle, key.abi, $0, context.flags, repeatMode.rawValue, &edit))
        }
        return PunctuationEdit(composition: try snapshot(edit.view), deleteBefore: edit.delete_before,
                               suffix: copy(edit.punctuation_suffix))
    }

    public func select(_ index: Int, context: InputContext) throws -> Composition {
        guard index >= 0 else { throw EngineError(status: FUSION_IME_OUT_OF_RANGE) }
        return try snapshot { view in
            try withUTF8(context.before ?? "") {
                try check(fusion_ime_session_select(handle, index, $0, context.flags, view))
            }
        }
    }

    public func clear() throws {
        defer { afterEvent?(self) }
        var view = fusion_ime_session_view()
        try check(fusion_ime_session_clear(handle, &view))
    }

    public func refresh(context: InputContext) throws -> Composition {
        try snapshot { view in
            try withUTF8(context.before ?? "") {
                try check(fusion_ime_session_refresh(handle, $0, context.refreshFlags, view))
            }
        }
    }

    public func takeMemoryStatusChanged() throws -> Bool {
        var changed: UInt8 = 0
        try check(fusion_ime_session_take_memory_status_changed(handle, &changed))
        return changed != 0
    }

    private func snapshot(_ call: (UnsafeMutablePointer<fusion_ime_session_view>) throws -> Void) throws -> Composition {
        // Copy ABI buffers before polling, which can advance the engine's retry.
        defer { afterEvent?(self) }
        var view = fusion_ime_session_view()
        try call(&view)
        return try snapshot(view)
    }

    private func snapshot(_ view: fusion_ime_session_view) throws -> Composition {
        var predicting: UInt8 = 0
        try check(fusion_ime_session_is_predicting(handle, &predicting))
        var full: UInt8 = 0
        try check(fusion_ime_session_is_composition_full(handle, &full))
        let minimumNoteCapacity = engine.showsShapeCodes ? Int(FUSION_IME_SHAPE_NOTE_MAX_BYTES) : 0
        // All Swift strings own their storage before the next mutating ABI call.
        let candidates = try (0..<view.candidate_count).map { index in
            var view = fusion_ime_session_candidate_view()
            try check(fusion_ime_session_candidate(handle, index, &view))
            let candidate = view.candidate
            let noteCapacity = view.needs_kana_note != 0
                ? max(candidate.reading.len, candidate.annotation.len) : candidate.annotation.len
            return Candidate(
                text: copy(candidate.text), reading: copy(candidate.reading),
                annotation: copy(candidate.annotation),
                language: Language(rawValue: candidate.language) ?? .other,
                needsKanaNote: view.needs_kana_note != 0, coveredKeys: candidate.covered_keys,
                note: try displayNote(index, capacity: max(noteCapacity, minimumNoteCapacity)),
                predicted: candidate.source == FUSION_IME_SOURCE_LONG_WORD_PREDICTION
            )
        }
        return Composition(
            handled: view.handled != 0, commit: copy(view.commit),
            selected: copy(view.selected), remaining: copy(view.remaining), candidates: candidates,
            page: CandidatePage(index: view.page_index, hasPrevious: view.has_previous != 0, hasNext: view.has_next != 0),
            forcedLanguage: Language(rawValue: view.forced_language) ?? .auto,
            punctuation: view.punctuation_mode == FUSION_IME_PUNCT_ALWAYS_FULLWIDTH ? .alwaysFullwidth : .followLanguage,
            isPredicting: predicting != 0, isCompositionFull: full != 0
        )
    }

    private func displayNote(_ index: Int, capacity: Int) throws -> String {
        guard capacity > 0 else { return "" }
        return try String(unsafeUninitializedCapacity: capacity) { buffer in
            var length = 0
            try check(fusion_ime_session_candidate_note(handle, index, buffer.baseAddress, buffer.count, &length))
            return length
        }
    }
}
