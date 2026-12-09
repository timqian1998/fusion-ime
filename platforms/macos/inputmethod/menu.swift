import AppKit
import FusionKit
import InputMethodKit
import ObjectiveC

enum MenuCommand {
    case englishMode, scheme(String), autocorrect, settingsWindow, guide
    case incognito, memory(MemoryCommand)
    case settingsFile, logs, about
}

extension FusionInputController {
    static let menuSchemes = ["quanpin", "xiaohe", "weiruan"]

    /// Only top-level items: on macOS 26 a pick inside a submenu reaches IMK
    /// as the first item of that submenu (M13). Everything else is in the
    /// settings window.
    func makeMenu() -> NSMenu {
        guard let runtime = InputMethodRuntime.shared else { return NSMenu() }
        runtime.reloadSettings()
        menuCommands.removeAll(keepingCapacity: true)
        let settings = runtime.settings
        let menu = NSMenu()
        menu.autoenablesItems = false

        add(settings.englishMode ? "切换为融合（当前：纯英文）" : "切换为纯英文（当前：融合）", .englishMode, to: menu)
        menu.addItem(.separator())
        for scheme in runtime.schemes where Self.menuSchemes.contains(scheme.id) || scheme.id == settings.scheme {
            add(scheme.name, .scheme(scheme.id), to: menu, checked: scheme.id == settings.scheme)
        }
        menu.addItem(.separator())
        add("自动纠错", .autocorrect, to: menu, checked: settings.autocorrect)
        add("设置…", .settingsWindow, to: menu)
        add(UsageGuide.menuTitle, .guide, to: menu)

        menu.addItem(.separator())
        add("无痕模式", .incognito, to: menu, checked: settings.incognito)
        for command in MemoryCommand.fileCommands {
            add(command.rawValue, .memory(command), to: menu, enabled: !settings.incognito)
        }
        if let issue = runtime.memoryStatus?.lastError {
            let status = NSMenuItem(title: "学习记录没能保存：\(issue.reason)", action: nil, keyEquivalent: "")
            status.isEnabled = false
            menu.addItem(status)
            add(MemoryCommand.retry.rawValue, .memory(.retry), to: menu)
        }
        menu.addItem(.separator())
        add("打开设置文件", .settingsFile, to: menu)
        add("打开日志文件夹", .logs, to: menu)
        add("关于", .about, to: menu)
        return menu
    }

    private func add(_ title: String, _ command: MenuCommand, to menu: NSMenu,
                     checked: Bool = false, enabled: Bool = true) {
        let item = NSMenuItem(title: title, action: Self.menuSelector(at: menuCommands.count), keyEquivalent: "")
        item.target = self
        item.tag = menuCommands.count
        item.state = checked ? .on : .off
        item.isEnabled = enabled
        menuCommands.append(command)
        menu.addItem(item)
    }

    /// Every command gets its own selector, and the selector alone decides
    /// what runs; the item in the IMK dictionary is ignored. IMK looks the
    /// item up again from the title the menu bar sends, so the item can be
    /// wrong even when the selector is right (M13). Methods are added on
    /// demand.
    static func menuSelector(at index: Int) -> Selector {
        let selector = NSSelectorFromString("fusionMenuCommand\(index):")
        guard !instancesRespond(to: selector) else { return selector }
        let body: @convention(block) (FusionInputController, AnyObject?) -> Void = { controller, sender in
            controller.runMenuCommand(at: index, sender: sender)
        }
        class_addMethod(self, selector, imp_implementationWithBlock(body), "v@:@")
        return selector
    }

    private func runMenuCommand(at index: Int, sender: AnyObject?) {
        guard menuCommands.indices.contains(index), let runtime = InputMethodRuntime.shared else { return }
        let info = sender as? [String: Any]
        let client = (info?[kIMKCommandClientName as String] as? IMKTextInput) ?? self.client()
        runtime.reloadSettings()
        var settings = runtime.settings
        switch menuCommands[index] {
        case .scheme(let id):
            settings.scheme = id
        case .settingsWindow:
            let host = NSWorkspace.shared.frontmostApplication
            // Let the input source menu close before requesting activation.
            DispatchQueue.main.async { [weak self] in
                SettingsForm.show(runtime: runtime, returningTo: host) { [weak self] in
                    self?.menuSettingsChanged(runtime, client: client)
                }
            }
            return
        case .guide:
            let host = NSWorkspace.shared.frontmostApplication
            // Let the input source menu close before requesting activation.
            DispatchQueue.main.async { GuideWindow.show(runtime: runtime, returningTo: host) }
            return
        case .autocorrect:
            settings.autocorrect.toggle()
        case .incognito:
            settings.incognito.toggle()
            runtime.save(settings)
            guard runtime.settings.incognito == settings.incognito else { return }
            menuSettingsChanged(runtime, client: client)
            showPrivacyHint(runtime, client: client)
            return
        case .memory(let command):
            guard command == .retry || !settings.incognito else { return }
            let host = NSWorkspace.shared.frontmostApplication
            // Let the input source menu close before requesting activation.
            DispatchQueue.main.async { [weak self] in
                runtime.reloadSettings()
                guard command == .retry || !runtime.settings.incognito else { return }
                let changed = MemoryPanels.whileActive(returningTo: host) {
                    command.run(engine: runtime.engine, dialogs: MemoryPanels())
                }
                runtime.refreshMemoryStatus()
                if changed {
                    runtime.memoryChanged()
                    self?.menuSettingsChanged(runtime, client: client)
                }
                self?.syncMemoryStatus(runtime, client: client)
            }
            return
        case .englishMode:
            toggleEnglishMode(runtime, client: client)
            return
        case .settingsFile:
            do {
                if !FileManager.default.fileExists(atPath: runtime.file.url.path) {
                    try runtime.file.save(settings)
                }
                if !NSWorkspace.shared.open(runtime.file.url) { InputMethodRuntime.log(.openSettings) }
            } catch { InputMethodRuntime.log(.openSettings) }
            return
        case .logs:
            do {
                try FileManager.default.createDirectory(at: InputMethodRuntime.logs, withIntermediateDirectories: true)
                if !NSWorkspace.shared.open(InputMethodRuntime.logs) { InputMethodRuntime.log(.openLogs) }
            } catch { InputMethodRuntime.log(.openLogs) }
            return
        case .about:
            AboutPanel.show(runtime: runtime)
            return
        }
        runtime.save(settings)
        menuSettingsChanged(runtime, client: client)
    }
}
