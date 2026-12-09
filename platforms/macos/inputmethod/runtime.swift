import AppKit
import FusionKit

final class InputMethodRuntime {
    enum Failure: String {
        case dictionaryOpen = "dictionary-open"
        case dictionaryFormat = "dictionary-format"
        case dictionarySet = "dictionary-set"
        case settingsRead = "settings-read"
        case settingsApply = "settings-apply"
        case settingsWrite = "settings-write"
        case auxiliaryLoad = "auxiliary-load"
        case memoryFile = "memory-file"
        case memoryStatus = "memory-status"
        case memoryMaintenance = "memory-maintenance"
        case schemeCatalog = "scheme-catalog"
        case sessionCreate = "session-create"
        case sessionUpdate = "session-update"
        case openSettings = "open-settings"
        case openLogs = "open-logs"
        case openDocument = "open-document"
        case serverStart = "server-start"
    }

    struct DictionaryLocation {
        enum Source: String {
            case development = "开发目录"
            case bundle = "App 内"
            case cache = "缓存目录"
            case explicit = "指定目录"
        }

        let source: Source
        let directory: URL

        static func searchOrder(
            developmentHome: String? = ProcessInfo.processInfo.environment["FUSION_IME_HOME"],
            bundle: Bundle = .main,
            home: URL = InputMethodRuntime.home
        ) -> [Self] {
            var locations: [Self] = []
            if let developmentHome, !developmentHome.isEmpty {
                let directory = URL(fileURLWithPath: developmentHome, isDirectory: true)
                    .appendingPathComponent("dict", isDirectory: true)
                locations.append(Self(source: .development, directory: directory))
            }
            if let resources = bundle.resourceURL {
                locations.append(Self(source: .bundle, directory: resources.appendingPathComponent("dict", isDirectory: true)))
            }
            locations.append(Self(source: .cache,
                                  directory: home.appendingPathComponent("Library/Caches/fusion-ime/dict", isDirectory: true)))
            return locations
        }
    }

    static let home = FileManager.default.homeDirectoryForCurrentUser
    static let logs = home.appendingPathComponent("Library/Logs/fusion-ime", isDirectory: true)

    // The IMK server and its controllers use the main run loop.
    static var shared: InputMethodRuntime?
    weak var activeController: FusionInputController?
    let engine: Engine
    static func supportDirectory(override path: String?) -> URL {
        if let path, !path.isEmpty { return URL(fileURLWithPath: path, isDirectory: true) }
        return home.appendingPathComponent("Library/Application Support/fusion-ime", isDirectory: true)
    }

    private static let settingsFile = SettingsFile(url: supportDirectory(
        override: ProcessInfo.processInfo.environment["FUSION_IME_SUPPORT_DIR"]
    ).appendingPathComponent("settings.json"))
    let file: SettingsFile
    let auxiliaryFile: URL
    private(set) var settings = Settings()
    private(set) var revision = 0
    private(set) var schemes: [Scheme] = [.fullPinyin]
    private(set) var dictionaryLocation: DictionaryLocation?
    private(set) var memoryStatus: MemoryStatus?
    private var memoryWarningPending = false
    private var settingsReadFailed = false
    private var invalidSettings: Settings?
    private static let idleInterval: TimeInterval = 1
    private let now: () -> TimeInterval
    private let reportFailure: (Failure) -> Void
    /// M23: macOS has no after-commit prediction (user 2026-12-09: 去掉，手机保留),
    /// even when an old settings file turned it on. Tests can enable it to
    /// keep the controller's prediction path covered.
    private let predictionAfterCommit: Bool
    private var editDepth = 0
    private var lastEdit: TimeInterval = 0
    private var boundaryMaintenancePending = false
    private var memoryTimer: Timer?
    private var guideHintDone: Bool?

    init(file: SettingsFile = InputMethodRuntime.settingsFile,
         dictionary: URL? = nil,
         dictionaryLocations: [DictionaryLocation] = DictionaryLocation.searchOrder(),
         schemesURL: URL? = Bundle.main.url(forResource: "shuangpin_schemes", withExtension: "json"),
         now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
         predictionAfterCommit: Bool = false,
         log: @escaping (Failure) -> Void = InputMethodRuntime.log) throws {
        self.file = file
        self.predictionAfterCommit = predictionAfterCommit
        let directory = file.url.deletingLastPathComponent()
        auxiliaryFile = directory.appendingPathComponent("aux_xiaohe.tsv")
        self.now = now
        reportFailure = log
        engine = try Engine()
        _ = readSettings()
        loadAuxiliaryTable()
        let memory = directory.appendingPathComponent("memory.log")
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        // Even if the initial read fails, the engine can keep the path and retry.
        do { try engine.setMemoryFile(memory) }
        catch { log(.memoryFile) }
        refreshMemoryStatus()
        do {
            guard let url = schemesURL else { throw CocoaError(.fileNoSuchFile) }
            schemes = try Scheme.catalog(at: url)
        } catch {
            log(.schemeCatalog)
        }
        let locations = dictionary.map { [DictionaryLocation(source: .explicit, directory: $0)] } ?? dictionaryLocations
        var failure = Failure.dictionaryOpen
        for location in locations {
            do {
                try engine.attachDictionaries(at: location.directory)
                dictionaryLocation = location
                return
            } catch let error as EngineError where error.status == 6 {
                continue
            } catch let error as EngineError where error.status == 7 {
                failure = .dictionaryFormat
            } catch {
                failure = .dictionarySet
            }
        }
        log(failure)
    }

    deinit { memoryTimer?.invalidate() }

    func beginEditing() { editDepth += 1 }

    func endEditing() {
        editDepth -= 1
        guard editDepth == 0 else { return }
        lastEdit = now()
        guard memoryTimer == nil else { return }
        let timer = Timer(timeInterval: Self.idleInterval, repeats: true) { [weak self] _ in
            self?.checkIdleMemoryMaintenance()
        }
        timer.tolerance = 0.1
        memoryTimer = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    func checkIdleMemoryMaintenance() {
        guard memoryTimer != nil, editDepth == 0,
              boundaryMaintenancePending || now() - lastEdit >= Self.idleInterval else { return }
        maintainMemoryAtBoundary()
    }

    func observeTermination(of application: NSApplication, center: NotificationCenter = .default) -> NSObjectProtocol {
        center.addObserver(forName: NSApplication.willTerminateNotification, object: application, queue: nil) { [weak self] _ in
            self?.maintainMemoryAtBoundary()
        }
    }

    func maintainMemoryAtBoundary() {
        // IMK client calls can reenter the controller while an edit is in progress.
        guard editDepth == 0 else {
            boundaryMaintenancePending = true
            return
        }
        boundaryMaintenancePending = false
        memoryTimer?.invalidate()
        memoryTimer = nil
        do { _ = try engine.maintainMemory() }
        catch { reportFailure(.memoryMaintenance) }
        refreshMemoryStatus()
        if let controller = activeController {
            controller.syncMemoryStatus(self, client: controller.client())
        }
    }

    func reloadSettings() {
        if readSettings() { loadAuxiliaryTable() }
    }

    private func readSettings() -> Bool {
        var loaded: Settings
        do {
            loaded = try file.load()
            loaded.predictAfterCommit = loaded.predictAfterCommit && predictionAfterCommit
            settingsReadFailed = false
        } catch {
            if !settingsReadFailed { Self.log(.settingsRead) }
            settingsReadFailed = true
            return false
        }
        guard loaded != settings, loaded != invalidSettings else { return false }
        do {
            try engine.update(loaded)
            settings = loaded
            revision += 1
            invalidSettings = nil
            return true
        } catch {
            invalidSettings = loaded
            Self.log(.settingsApply)
            return false
        }
    }

    // Ctrl+. has already updated the engine when it arrives here. Restore the
    // previous settings if saving fails, just as for a menu edit.
    func save(_ updated: Settings) {
        var updated = updated
        updated.predictAfterCommit = updated.predictAfterCommit && predictionAfterCommit
        guard updated != settings else { return }
        do {
            try engine.update(updated)
        } catch {
            Self.log(.settingsApply)
            return
        }
        do {
            try file.save(updated)
            settings = updated
            invalidSettings = nil
            loadAuxiliaryTable()
        } catch {
            Self.log(.settingsWrite)
            do { try engine.update(settings) } catch { Self.log(.settingsApply) }
        }
        revision += 1
    }

    /// The settings.json field behind the one-time 使用指南 hint (M27). It is
    /// not part of `Settings`, which iOS shares; `SettingsFile.save` keeps it.
    static let guideHintKey = "guide_hint_shown"

    /// Whether the one-time 使用指南 hint is still due. A fresh install has no
    /// settings file yet. A file without the field comes from 1.0.0 or
    /// earlier, whose user has typed with the input method before, so only a
    /// missing file or an explicit `false` shows the hint.
    var guideHintPending: Bool {
        if let guideHintDone { return !guideHintDone }
        let done: Bool
        if !FileManager.default.fileExists(atPath: file.url.path) {
            done = false
        } else if let value = try? file.extraField(Self.guideHintKey) as? Bool {
            done = value
        } else {
            done = true
        }
        guideHintDone = done
        return !done
    }

    func markGuideHintShown() {
        guideHintDone = true
        do { try file.setExtraField(Self.guideHintKey, true) } catch { Self.log(.settingsWrite) }
    }

    private func loadAuxiliaryTable() {
        var path: URL? = auxiliaryFile
        do {
            _ = try FileManager.default.attributesOfItem(atPath: auxiliaryFile.path)
        } catch let error as CocoaError where error.code == .fileNoSuchFile || error.code == .fileReadNoSuchFile {
            path = nil
        } catch {
            // Let the engine clear its previous table and report the read failure.
        }
        do {
            try engine.loadAuxiliary(at: path)
        } catch {
            reportFailure(.auxiliaryLoad)
        }
    }

    func importAuxiliary(from source: URL) throws -> AuxiliaryImportReport {
        let report = try engine.importAuxiliary(from: source, to: auxiliaryFile)
        if report.error == nil { revision += 1 }
        return report
    }

    func memoryChanged() { revision += 1 }

    func makeSession() throws -> Session {
        try engine.makeSession { [weak self] session in
            self?.pollMemoryStatus(session)
        }
    }

    private func pollMemoryStatus(_ session: Session) {
        do {
            if try session.takeMemoryStatusChanged() { refreshMemoryStatus() }
        } catch { Self.log(.memoryStatus) }
    }

    func refreshMemoryStatus() {
        do {
            let status = try engine.memoryStatus()
            if status.lastError == nil {
                memoryWarningPending = false
            } else if memoryStatus?.lastError == nil {
                memoryWarningPending = true
            }
            memoryStatus = status
        } catch { Self.log(.memoryStatus) }
    }

    func takeMemoryWarning() -> Bool {
        defer { memoryWarningPending = false }
        return memoryWarningPending
    }

    static func log(_ failure: Failure) {
        let manager = FileManager.default
        do {
            try manager.createDirectory(at: logs, withIntermediateDirectories: true)
            let url = logs.appendingPathComponent("imk-\(ProcessInfo.processInfo.processIdentifier).log")
            if !manager.fileExists(atPath: url.path) {
                _ = manager.createFile(atPath: url.path, contents: nil)
            }
            let file = try FileHandle(forWritingTo: url)
            defer { try? file.close() }
            try file.seekToEnd()
            try file.write(contentsOf: Data((failure.rawValue + "\n").utf8))
        } catch {
            // Keep the IME usable if the log directory cannot be written.
        }
    }
}
