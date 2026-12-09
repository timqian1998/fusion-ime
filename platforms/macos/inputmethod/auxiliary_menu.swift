import AppKit
import FusionKit

enum AuxiliaryPanels {
    static func run(using runtime: InputMethodRuntime) -> Bool {
        let panel = NSOpenPanel()
        panel.title = "导入小鹤形码表"
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let source = panel.url else { return false }
        runtime.reloadSettings()
        let notice = importTable(from: source, using: runtime)
        notice.makeAlert().runModal()
        return notice.succeeded
    }

    static func importTable(from source: URL, using runtime: InputMethodRuntime) -> AuxiliaryImportNotice {
        do {
            let report = try runtime.importAuxiliary(from: source)
            if let error = report.error {
                var detail = error.description
                if error == .notXiaohe { detail += "\n已保留原来的表。" }
                return AuxiliaryImportNotice(succeeded: false, detail: detail)
            }
            var detail = report.description
            if !runtime.settings.auxiliary || runtime.settings.auxiliaryScheme != .xiaohe {
                detail += "\n\n在『辅助码』里选『小鹤形』即可使用"
            }
            return AuxiliaryImportNotice(succeeded: true, detail: detail)
        } catch {
            let status = (error as? EngineError).map { "（引擎状态码 \($0.status)）" } ?? ""
            return AuxiliaryImportNotice(succeeded: false, detail: "无法导入形码表" + status)
        }
    }
}

struct AuxiliaryImportNotice {
    let succeeded: Bool
    let detail: String

    func makeAlert() -> NSAlert {
        let alert = NSAlert()
        alert.alertStyle = succeeded ? .informational : .warning
        alert.messageText = succeeded ? "小鹤形码表导入成功。" : "小鹤形码表导入失败。"
        alert.informativeText = detail
        let symbol = succeeded ? "checkmark.circle.fill" : "exclamationmark.triangle.fill"
        let color: NSColor = succeeded ? .systemGreen : .systemOrange
        let configuration = NSImage.SymbolConfiguration(pointSize: 48, weight: .regular)
            .applying(.init(paletteColors: [.white, color]))
        alert.icon = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(configuration)
        alert.addButton(withTitle: "好")
        return alert
    }
}
