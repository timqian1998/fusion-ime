import Foundation

public enum AppGroupProbe {
    private static let group = "group.io.github.timqian1998.fusionime"
    private static let marker = "app-group-version.txt"

    public static var container: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    }

    public static func writeAppMarker(in container: URL?, version: String) throws {
        guard let container else { return }
        let directory = container.appendingPathComponent("fusion-ime", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let file = directory.appendingPathComponent(marker)
        let data = Data("\(version)\n".utf8)
        // 1.0.3 (8) and earlier also wrote the launch time, so their files are replaced here.
        if (try? Data(contentsOf: file)) == data { return }
        try data.write(to: file, options: .atomic)
    }

    public static func check(in container: URL?) -> (container: Bool, read: Bool, write: Bool) {
        guard let container else { return (false, false, false) }
        let directory = container.appendingPathComponent("fusion-ime", isDirectory: true)
        let read = (try? Data(contentsOf: directory.appendingPathComponent(marker))) != nil
        let probe = directory.appendingPathComponent("keyboard-probe-\(UUID().uuidString)")
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try Data().write(to: probe, options: .atomic)
            try? FileManager.default.removeItem(at: probe)
            return (true, read, true)
        } catch {
            return (true, read, false)
        }
    }
}
