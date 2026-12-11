import Darwin
import Foundation
import FusionKit

public struct AppPreferences {
    public enum LocationError: Error { case groupUnavailable }

    public static var defaults: Settings {
        var settings = Settings()
        settings.predictAfterCommit = true
        return settings
    }

    public let directory: URL?

    public init(container: URL?) {
        directory = container?.appendingPathComponent("fusion-ime", isDirectory: true)
    }

    public func load() throws -> Settings {
        guard let directory else { throw LocationError.groupUnavailable }
        let file = Self.settingsFile(in: directory)
        do {
            _ = try FileManager.default.attributesOfItem(atPath: file.url.path)
        } catch let error as CocoaError where error.code == .fileNoSuchFile || error.code == .fileReadNoSuchFile {
            return Self.defaults
        }
        return try file.load()
    }

    public func save(_ settings: Settings) throws {
        guard let directory else { throw LocationError.groupUnavailable }
        try Self.settingsFile(in: directory).save(settings)
    }

    public func loadKeyHaptics() throws -> Bool {
        guard let directory else { throw LocationError.groupUnavailable }
        do { return try JSONDecoder().decode(Bool.self, from: Data(contentsOf: Self.hapticsFile(in: directory))) }
        catch let error as CocoaError where error.code == .fileReadNoSuchFile { return false }
    }

    public func saveKeyHaptics(_ enabled: Bool) throws {
        guard let directory else { throw LocationError.groupUnavailable }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try JSONEncoder().encode(enabled).write(to: Self.hapticsFile(in: directory), options: .atomic)
    }

    private static func hapticsFile(in directory: URL) -> URL {
        directory.appendingPathComponent("key-haptics.json")
    }

    @discardableResult
    public func requestClear() throws -> UUID {
        guard let directory else { throw LocationError.groupUnavailable }
        let request = UUID()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try Self.write(request, to: directory.appendingPathComponent("clear-memory-request"))
        return request
    }

    fileprivate static func settingsFile(in directory: URL) -> SettingsFile {
        SettingsFile(url: directory.appendingPathComponent("settings.json"))
    }

    fileprivate static func write(_ request: UUID, to url: URL) throws {
        try Data(request.uuidString.utf8).write(to: url, options: .atomic)
    }
}

/// One instance lives with the process's shared engine. The extension only reads Group files.
public final class KeyboardPreferences {
    public enum Source: String { case group, local, `default` }

    private struct CachedSettings {
        let modified: Date
        let settings: Settings?
    }

    private let local: URL?
    private let groupContainer: () -> URL?
    private var cache: [URL: CachedSettings] = [:]
    private var clearedInProcess: UUID?

    public init(local: URL?, groupContainer: @escaping () -> URL?) {
        self.local = local
        self.groupContainer = groupContainer
    }

    public func load() -> (settings: Settings, source: Source) {
        if let group = AppPreferences(container: groupContainer()).directory,
           let settings = readSettings(in: group) { return (settings, .group) }
        if let local, let settings = readSettings(in: local) { return (settings, .local) }
        return (AppPreferences.defaults, .default)
    }

    private func readSettings(in directory: URL) -> Settings? {
        let file = AppPreferences.settingsFile(in: directory)
        guard FileManager.default.isReadableFile(atPath: file.url.path),
              let attrs = try? FileManager.default.attributesOfItem(atPath: file.url.path),
              let modified = attrs[.modificationDate] as? Date else {
            cache.removeValue(forKey: file.url)
            return nil
        }
        if let cached = cache[file.url], cached.modified == modified { return cached.settings }
        let settings = try? file.load()
        cache[file.url] = CachedSettings(modified: modified, settings: settings)
        return settings
    }

    @discardableResult
    public func processClear(_ clear: () -> Bool) throws -> UUID? {
        guard let local, let group = AppPreferences(container: groupContainer()).directory else { return nil }
        let requestFile = group.appendingPathComponent("clear-memory-request")
        let marker = local.appendingPathComponent("clear-memory-handled")
        guard let pending = Self.readRequest(at: requestFile), pending != Self.readRequest(at: marker) else { return nil }

        // Multiple extension processes can share the keyboard container. Serialize
        // the reset and acknowledgement, then read the current request under the lock.
        let lock = local.appendingPathComponent("clear-memory-lock")
        let descriptor = open(lock.path, O_CREAT | O_WRONLY, S_IRUSR | S_IWUSR)
        guard descriptor >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        defer { close(descriptor) }
        guard flock(descriptor, LOCK_EX) == 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        guard let request = Self.readRequest(at: requestFile),
              request != Self.readRequest(at: marker) else { return nil }
        // Retrying a failed acknowledgement must not erase learning added since the clear.
        let needsClear = request != clearedInProcess
        if needsClear {
            guard clear() else { return nil }
            clearedInProcess = request
        }
        try AppPreferences.write(request, to: marker)
        return request
    }

    private static func readRequest(at url: URL) -> UUID? {
        guard let data = try? Data(contentsOf: url), data.count == 36 else { return nil }
        return UUID(uuidString: String(decoding: data, as: UTF8.self))
    }
}
