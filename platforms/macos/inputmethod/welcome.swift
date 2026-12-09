import AppKit
import Carbon
import FusionKit

/// What a double-click on FusionIME.app shows before the input method is in
/// use (M28). The Mac has no installer, so this stands in for the last page
/// of the Windows installer (T68): open the keyboard settings, open the guide.
/// It never appears on its own, only when the user opens the app.
enum Welcome {
    enum Stage: Equatable {
        /// Outside an Input Methods folder, e.g. still inside the dmg.
        case notInstalled
        /// Installed, but no Fusion IME input mode has been added yet.
        case notAdded
    }

    static let title = "欢迎使用融合输入法"
    static let keyboardSettingsTitle = "打开键盘设置"
    static let guideTitle = "打开使用指南"
    /// System Settings → Keyboard. The page has no address for its input
    /// sources list, so the steps say where to click from there.
    static let keyboardSettingsURL = URL(string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension")!

    /// nil when the input method is already in use, so it starts quietly as
    /// before. `added` is asked only for a copy inside an Input Methods folder.
    static func stage(bundle: URL, added: () -> Bool) -> Stage? {
        guard bundle.deletingLastPathComponent().lastPathComponent == "Input Methods" else { return .notInstalled }
        return added() ? nil : .notAdded
    }

    /// Whether the user has added one of this bundle's input modes. The input
    /// method entry itself can stay enabled after its mode is removed, so this
    /// looks for an enabled source that can be selected.
    static func inputModeAdded(bundleIdentifier: String) -> Bool {
        let filter = [kTISPropertyBundleID as String: bundleIdentifier] as CFDictionary
        let sources = (TISCreateInputSourceList(filter, false)?.takeRetainedValue() as? [TISInputSource]) ?? []
        return sources.contains { flag($0, kTISPropertyInputSourceIsEnabled) && flag($0, kTISPropertyInputSourceIsSelectCapable) }
    }

    private static func flag(_ source: TISInputSource, _ key: CFString) -> Bool {
        guard let value = TISGetInputSourceProperty(source, key) else { return false }
        return CFBooleanGetValue(Unmanaged<CFBoolean>.fromOpaque(value).takeUnretainedValue())
    }

    static func lead(_ stage: Stage) -> String {
        switch stage {
        case .notInstalled: "融合输入法要先装进系统的输入法文件夹，才能用来打字："
        case .notAdded: "融合输入法已经装好，还要在系统设置里添加一次："
        }
    }

    private static let addSteps = "在「文字输入」里点「输入法」旁边的「编辑…」，再点左下角的「＋」，在「简体中文」下选「融合输入法」，点「添加」。"

    static func steps(_ stage: Stage) -> [String] {
        switch stage {
        case .notInstalled:
            ["把 FusionIME.app 拖到 dmg 里的「Input Methods」文件夹（也就是 /资源库/Input Methods），按提示输入管理员密码。",
             "注销 macOS 再重新登录。",
             "点「\(keyboardSettingsTitle)」，" + addSteps]
        case .notAdded:
            ["点「\(keyboardSettingsTitle)」，" + addSteps,
             "从菜单栏的输入法菜单切到「融合输入法」，直接打字就行。"]
        }
    }

    static func note(_ stage: Stage) -> String {
        switch stage {
        case .notInstalled: "装好以后，从菜单栏的输入法菜单切到「融合输入法」就能打字，使用指南也在那个菜单里。"
        case .notAdded: "列表里找不到的话，先注销再重新登录。使用指南以后也能在输入法菜单里打开。"
        }
    }

    /// The scheme for the guide when there is no runtime: read the settings
    /// file, never write it, so a later first activation still counts as a
    /// fresh install (M27). Without a file the examples use 全拼.
    static func guideScheme(file: SettingsFile, schemesURL: URL?) -> (id: String, name: String) {
        let id = (try? file.load().scheme) ?? Scheme.fullPinyin.id
        let schemes = schemesURL.flatMap { try? Scheme.catalog(at: $0) } ?? [.fullPinyin]
        return (id, schemes.first { $0.id == id }?.name ?? id)
    }

    /// Run `action` once neither the welcome nor the guide window is left on
    /// screen. Before the install nothing else needs the process, so it quits.
    static func afterLastWindow(_ action: @escaping () -> Void) -> NSObjectProtocol {
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { _ in
            // The closing window is still visible during the notification.
            DispatchQueue.main.async {
                let open = [WelcomeWindow.shown?.window, GuideWindow.shown?.window].contains { $0?.isVisible == true }
                if !open { action() }
            }
        }
    }
}

final class WelcomeWindow: NSObject, NSWindowDelegate {
    private(set) static var shown: WelcomeWindow?
    private static let width: CGFloat = 500

    let stage: Welcome.Stage
    let window: NSWindow
    let keyboardSettings = NSButton(title: Welcome.keyboardSettingsTitle, target: nil, action: nil)
    let guide = NSButton(title: Welcome.guideTitle, target: nil, action: nil)
    let done = NSButton(title: "好", target: nil, action: nil)
    private let openURL: (URL) -> Void
    private let showGuide: () -> Void

    init(stage: Welcome.Stage, openURL: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
         showGuide: @escaping () -> Void) {
        self.stage = stage
        self.openURL = openURL
        self.showGuide = showGuide
        window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable], backing: .buffered, defer: true)
        super.init()
        window.title = Welcome.title
        window.isReleasedWhenClosed = false
        window.delegate = self
        keyboardSettings.target = self
        keyboardSettings.action = #selector(keyboardSettingsClicked(_:))
        guide.target = self
        guide.action = #selector(guideClicked(_:))
        done.target = self
        done.action = #selector(doneClicked(_:))
        done.keyEquivalent = "\r"
        let content = makeContent()
        window.contentView = content
        content.layoutSubtreeIfNeeded()
        window.setContentSize(content.fittingSize)
    }

    /// Every string the window shows, in order; for the tests.
    var texts: [String] {
        func collect(_ view: NSView) -> [String] {
            ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(collect)
        }
        return window.contentView.map(collect) ?? []
    }

    /// Show the window, or bring it back to the front if it is already open.
    @discardableResult
    static func show(stage: Welcome.Stage, showGuide: @escaping () -> Void) -> WelcomeWindow {
        let welcome = shown ?? WelcomeWindow(stage: stage, showGuide: showGuide)
        shown = welcome
        if !welcome.window.isVisible { welcome.window.center() }
        welcome.window.makeKeyAndOrderFront(nil)
        MemoryPanels.activate()
        return welcome
    }

    func windowWillClose(_ notification: Notification) {
        DispatchQueue.main.async { if Self.shown === self { Self.shown = nil } }
    }

    // The first two buttons keep the window open, like the Windows installer.
    @objc private func keyboardSettingsClicked(_ sender: NSButton) { openURL(Welcome.keyboardSettingsURL) }
    @objc private func guideClicked(_ sender: NSButton) { showGuide() }
    @objc private func doneClicked(_ sender: NSButton) { window.close() }

    private func makeContent() -> NSView {
        let margin: CGFloat = 24
        let iconSize: CGFloat = 64
        let textWidth = Self.width - 2 * margin - iconSize - 16
        func label(_ text: String, width: CGFloat, font: NSFont, color: NSColor = .labelColor) -> NSTextField {
            let field = NSTextField(wrappingLabelWithString: text)
            field.font = font
            field.textColor = color
            field.preferredMaxLayoutWidth = width
            field.widthAnchor.constraint(equalToConstant: width).isActive = true
            return field
        }

        let icon = NSImageView(image: NSApplication.shared.applicationIconImage)
        icon.translatesAutoresizingMaskIntoConstraints = false
        icon.widthAnchor.constraint(equalToConstant: iconSize).isActive = true
        icon.heightAnchor.constraint(equalToConstant: iconSize).isActive = true

        let numberWidth: CGFloat = 18
        let steps = NSGridView(views: Welcome.steps(stage).enumerated().map { index, step -> [NSView] in
            [label("\(index + 1).", width: numberWidth, font: .systemFont(ofSize: 13)),
             label(step, width: textWidth - numberWidth - 4, font: .systemFont(ofSize: 13))]
        })
        steps.rowAlignment = .firstBaseline
        steps.columnSpacing = 4
        steps.rowSpacing = 8

        let text = NSStackView(views: [
            label(Welcome.title, width: textWidth, font: .boldSystemFont(ofSize: 17)),
            label(Welcome.lead(stage), width: textWidth, font: .systemFont(ofSize: 13)),
            steps,
            label(Welcome.note(stage), width: textWidth, font: .systemFont(ofSize: 12), color: .secondaryLabelColor),
        ])
        text.orientation = .vertical
        text.alignment = .leading
        text.spacing = 12

        let top = NSStackView(views: [icon, text])
        top.orientation = .horizontal
        top.alignment = .top
        top.spacing = 16

        let buttons = NSStackView()
        buttons.orientation = .horizontal
        buttons.spacing = 8
        buttons.addView(keyboardSettings, in: .leading)
        buttons.addView(guide, in: .leading)
        buttons.addView(done, in: .trailing)

        let stack = NSStackView(views: [top, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 20
        stack.edgeInsets = NSEdgeInsets(top: margin, left: margin, bottom: 20, right: margin)
        buttons.widthAnchor.constraint(equalTo: top.widthAnchor).isActive = true
        return stack
    }
}
