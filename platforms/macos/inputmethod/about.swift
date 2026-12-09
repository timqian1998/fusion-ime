import AppKit
import FusionKit

/// The 关于 dialog: version, license, and the legal documents that ship in
/// Contents/Resources when the app is packaged for distribution (M15).
enum AboutPanel {
    static let license = "本软件以 GPL-3.0-only 许可发布。"
    static let documents = [(title: "许可证", file: "LICENSE"), (title: "第三方声明", file: "THIRD_PARTY_NOTICES.md")]

    static func version(_ bundle: Bundle = .main) -> String {
        let short = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        let build = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "?"
        return "版本 \(short)（\(build)）"
    }

    static func text(version: String, engine: String, dictionary: String) -> String {
        "\(version)\n引擎 \(engine)\n\(dictionary)\n\n\(license)"
    }

    /// Documents present in `resources`, in display order.
    static func availableDocuments(in resources: URL?) -> [(title: String, url: URL)] {
        guard let resources else { return [] }
        return documents.compactMap { document in
            let url = resources.appendingPathComponent(document.file)
            return FileManager.default.isReadableFile(atPath: url.path) ? (document.title, url) : nil
        }
    }

    /// Open a copy, so a save in the editor can never touch the signed bundle.
    @discardableResult
    static func openCopy(of url: URL, into directory: URL = FileManager.default.temporaryDirectory
        .appendingPathComponent("fusion-ime-about", isDirectory: true), open: (URL) -> Bool = openInTextEdit) -> URL? {
        let name = url.pathExtension.isEmpty ? url.lastPathComponent + ".txt" : url.lastPathComponent
        let copy = directory.appendingPathComponent(name)
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            if FileManager.default.fileExists(atPath: copy.path) { try FileManager.default.removeItem(at: copy) }
            try FileManager.default.copyItem(at: url, to: copy)
        } catch {
            return nil
        }
        return open(copy) ? copy : nil
    }

    private static func openInTextEdit(_ url: URL) -> Bool {
        let textEdit = URL(fileURLWithPath: "/System/Applications/TextEdit.app")
        guard FileManager.default.fileExists(atPath: textEdit.path) else { return NSWorkspace.shared.open(url) }
        NSWorkspace.shared.open([url], withApplicationAt: textEdit, configuration: NSWorkspace.OpenConfiguration())
        return true
    }

    static func show(runtime: InputMethodRuntime) {
        let alert = NSAlert()
        alert.messageText = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? "Fusion IME"
        let status = runtime.dictionaryLocation.map { "词典已加载（\($0.source.rawValue)）\n\($0.directory.path)" }
            ?? "词典不可用，仅提供原字母候选"
        alert.informativeText = text(version: version(), engine: Engine.version, dictionary: status)
        alert.addButton(withTitle: "好")
        let documents = availableDocuments(in: Bundle.main.resourceURL)
        for document in documents { alert.addButton(withTitle: document.title) }
        let index = alert.runModal().rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue - 1
        if documents.indices.contains(index) {
            if openCopy(of: documents[index].url) == nil { InputMethodRuntime.log(.openDocument) }
        }
    }
}
