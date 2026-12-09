import AppKit
import FusionKit
import UniformTypeIdentifiers

enum MemoryCommand: String {
    case export = "导出词库…"
    case `import` = "导入词库…"
    case clear = "清除学习记录…"
    case retry = "重试"

    static let fileCommands: [Self] = [.export, .import, .clear]

    // Return whether displayed candidates need to be refreshed.
    func run(engine: Engine, dialogs: MemoryDialogs) -> Bool {
        do {
            switch self {
            case .export:
                guard let url = dialogs.exportLocation() else { return false }
                let report = try engine.exportMemoryReport(to: url)
                if let issue = report.error {
                    dialogs.showResult("导出失败。\(issue.localizedText)。", detail: issue.message)
                } else {
                    dialogs.showResult("已导出词库，共 \(report.written) 条。")
                }
                return false
            case .import:
                guard let url = dialogs.importLocation() else { return false }
                let report = try engine.importMemoryReport(from: url)
                if let issue = report.error {
                    dialogs.showResult("导入失败。\(issue.localizedText)。", detail: issue.message)
                    return false
                }
                var summary = "已导入词库。\n新增 \(report.added) 条，合并 \(report.merged) 条，跳过 \(report.skipped) 条。"
                if let issue = report.firstIssue { summary += "\n首处异常在\(issue.localizedText)。" }
                dialogs.showResult(summary, detail: report.firstIssue?.message)
            case .clear:
                guard dialogs.confirmClear() else { return false }
                try engine.clearMemory()
            case .retry:
                if let issue = try engine.retryMemory() {
                    dialogs.showResult("重试失败。\(issue.localizedText)。", detail: issue.message)
                    return false
                }
            }
            return true
        } catch {
            let title = self == .clear ? "清除学习记录失败" : "无法打开词库操作对话框。"
            let detail = self == .clear ? "无法保存清除结果。请检查本机词库的访问权限。" : ""
            let status = (error as? EngineError).map { "（引擎状态码 \($0.status)）" } ?? ""
            dialogs.showResult(title, detail: detail + status)
            return false
        }
    }
}

protocol MemoryDialogs {
    func exportLocation() -> URL?
    func importLocation() -> URL?
    func confirmClear() -> Bool
    func showResult(_ title: String, detail: String?)
}

extension MemoryDialogs {
    func showResult(_ title: String) { showResult(title, detail: nil) }
}

struct MemoryPanels: MemoryDialogs {
    static func exportFilename(on date: Date) -> String {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.calendar = Calendar(identifier: .gregorian)
        format.dateFormat = "yyyy-MM-dd"
        return "fusion-ime-\(format.string(from: date)).tsv"
    }

    func exportLocation() -> URL? {
        let panel = NSSavePanel()
        panel.title = "导出词库"
        panel.allowedContentTypes = [.tabSeparatedText]
        panel.nameFieldStringValue = Self.exportFilename(on: Date())
        return panel.runModal() == .OK ? panel.url : nil
    }

    func importLocation() -> URL? {
        let panel = NSOpenPanel()
        panel.title = "导入词库"
        panel.allowedContentTypes = [.tabSeparatedText]
        return panel.runModal() == .OK ? panel.url : nil
    }

    func confirmClear() -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "清除学习记录？"
        alert.informativeText = "将清除本机共享的选词记录和用户词。此操作无法撤销。"
        alert.addButton(withTitle: "取消")
        let clear = alert.addButton(withTitle: "清除")
        clear.hasDestructiveAction = true
        return alert.runModal() == .alertSecondButtonReturn
    }

    func showResult(_ title: String, detail: String?) {
        let alert = NSAlert()
        alert.messageText = title
        if let detail {
            alert.alertStyle = .warning
            alert.informativeText = detail
        }
        alert.addButton(withTitle: "好")
        alert.runModal()
    }

    static func whileActive<T>(returningTo host: NSRunningApplication?, _ action: () -> T) -> T {
        activate()
        defer { returnActivation(to: host) }
        return action()
    }

    static func activate() {
        if #available(macOS 14, *) {
            NSApplication.shared.activate()
        } else {
            NSApplication.shared.activate(ignoringOtherApps: true)
        }
    }

    /// Give focus back to the app that was in front, unless the user has
    /// already moved on to another app.
    static func returnActivation(to host: NSRunningApplication?) {
        let app = NSApplication.shared
        let current = NSRunningApplication.current
        guard let host, host != current, !host.isTerminated, app.isActive else { return }
        if #available(macOS 14, *) {
            app.yieldActivation(to: host)
            _ = host.activate(from: current, options: [])
        } else {
            _ = host.activate(options: .activateIgnoringOtherApps)
        }
    }
}
