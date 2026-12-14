import AppKit
import FusionKit

/// The settings that used to sit in submenus of the input-source menu.
///
/// On macOS 26 the menu bar reports a pick inside a submenu as the first item
/// of that submenu (M13): IMK only receives the selector and title the menu
/// bar sends, so the shell cannot tell what the user picked. Top-level items
/// arrive correctly, so the menu keeps only top-level items and every
/// multi-choice setting lives in this window.
final class SettingsForm: NSObject, NSWindowDelegate {
    static let title = "融合输入法设置"
    static let shiftOptions: [(title: String, value: ShiftToggle)] = [
        ("左右都可以", .both), ("只用左 Shift", .left), ("只用右 Shift", .right), ("关闭", .off),
    ]
    static let auxiliaryOptions: [AuxiliaryScheme?] = [nil, .radical, .xiaohe]
    private static var shown: SettingsForm?

    let runtime: InputMethodRuntime
    let window: NSPanel
    /// Runs after every saved change, e.g. to refresh an active composition.
    var onChange: (() -> Void)?
    private var host: NSRunningApplication?

    let scheme = NSPopUpButton(frame: .zero, pullsDown: false)
    let candidateSize = NSPopUpButton(frame: .zero, pullsDown: false)
    let auxiliary = NSPopUpButton(frame: .zero, pullsDown: false)
    let showShapeCodes = NSButton(checkboxWithTitle: "显示形码", target: nil, action: nil)
    let importAuxiliary = NSButton(title: "导入小鹤形码表…", target: nil, action: nil)
    let punctuation = NSPopUpButton(frame: .zero, pullsDown: false)
    let punctuationRepeat = NSButton(checkboxWithTitle: "连按切换中英文标点", target: nil, action: nil)
    let shiftToggle = NSPopUpButton(frame: .zero, pullsDown: false)
    /// The shared wording with Windows (T76): what each group is, and a note.
    static let pagingNotes = ["PageUp、PageDown 始终可用", "第一页按减号，仍打日语长音", "Shift + 逗号、Shift + 句号"]
    let pagingArrows = NSButton(checkboxWithTitle: "方向键 ← →", target: nil, action: nil)
    let pagingMinusEqual = NSButton(checkboxWithTitle: "减号、等号 - =", target: nil, action: nil)
    let pagingBrackets = NSButton(checkboxWithTitle: "书名号键《 》", target: nil, action: nil)
    let chinese = NSButton(checkboxWithTitle: "中文", target: nil, action: nil)
    let japanese = NSButton(checkboxWithTitle: "日语", target: nil, action: nil)
    let english = NSButton(checkboxWithTitle: "英文", target: nil, action: nil)
    let autocorrect = NSButton(checkboxWithTitle: "自动纠错", target: nil, action: nil)
    let fuzzy: [NSButton]
    let allFuzzy = NSButton(title: "全开", target: nil, action: nil)
    let noFuzzy = NSButton(title: "全关", target: nil, action: nil)
    let guide = NSButton(title: UsageGuide.menuTitle, target: nil, action: nil)
    let done = NSButton(title: "完成", target: nil, action: nil)

    init(runtime: InputMethodRuntime) {
        self.runtime = runtime
        fuzzy = Settings.fuzzyGroups.map { NSButton(checkboxWithTitle: $0, target: nil, action: nil) }
        // macOS 26 refuses to bring the input method forward when the user
        // picks 设置… from the input menu (WindowServer: "Rejecting the
        // request ... activation count being 0"). An ordinary panel then
        // stays hidden behind the host. A floating non-activating panel that
        // stays up while we are inactive shows and takes clicks either way.
        window = NSPanel(contentRect: .zero, styleMask: [.titled, .closable, .nonactivatingPanel],
                         backing: .buffered, defer: true)
        super.init()
        window.title = Self.title
        window.isReleasedWhenClosed = false
        window.hidesOnDeactivate = false
        window.level = .floating
        window.delegate = self

        scheme.addItems(withTitles: runtime.schemes.map(\.name))
        candidateSize.addItems(withTitles: CandidateSize.allCases.map(\.title))
        auxiliary.addItems(withTitles: ["关", "部首（内置）", "小鹤形"])
        punctuation.addItems(withTitles: PunctuationMode.allCases.map(\.title))
        shiftToggle.addItems(withTitles: Self.shiftOptions.map(\.title))
        chinese.state = .on
        chinese.isEnabled = false
        done.keyEquivalent = "\r"

        let actions: [(NSControl, Selector)] = [
            (scheme, #selector(schemeChanged(_:))), (candidateSize, #selector(candidateSizeChanged(_:))),
            (auxiliary, #selector(auxiliaryChanged(_:))), (showShapeCodes, #selector(showShapeCodesChanged(_:))),
            (importAuxiliary, #selector(importAuxiliaryClicked(_:))), (punctuation, #selector(punctuationChanged(_:))),
            (punctuationRepeat, #selector(punctuationRepeatChanged(_:))), (shiftToggle, #selector(shiftToggleChanged(_:))),
            (pagingArrows, #selector(pagingChanged(_:))), (pagingMinusEqual, #selector(pagingChanged(_:))),
            (pagingBrackets, #selector(pagingChanged(_:))),
            (japanese, #selector(japaneseChanged(_:))), (english, #selector(englishChanged(_:))),
            (autocorrect, #selector(autocorrectChanged(_:))),
            (allFuzzy, #selector(allFuzzyClicked(_:))), (noFuzzy, #selector(noFuzzyClicked(_:))),
            (guide, #selector(guideClicked(_:))), (done, #selector(doneClicked(_:))),
        ] + fuzzy.map { ($0, #selector(fuzzyChanged(_:))) }
        for (control, action) in actions {
            control.target = self
            control.action = action
        }
        let content = makeContent()
        content.translatesAutoresizingMaskIntoConstraints = false
        let container = NSView()
        container.addSubview(content)
        // A vertical NSStackView aligned to the trailing edge ignores its
        // right edge inset, so the margins live here.
        let margin: CGFloat = 20
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: margin),
            container.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: margin),
            content.topAnchor.constraint(equalTo: container.topAnchor, constant: margin),
            container.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: margin),
        ])
        window.contentView = container
        reload()
        window.setContentSize(container.fittingSize)
    }

    /// Show the window, or bring it back to the front if it is already open.
    @discardableResult
    static func show(runtime: InputMethodRuntime, returningTo host: NSRunningApplication?,
                     onChange: (() -> Void)?) -> SettingsForm {
        let form = shown.flatMap { $0.runtime === runtime ? $0 : nil } ?? SettingsForm(runtime: runtime)
        shown = form
        if host != NSRunningApplication.current { form.host = host }
        form.onChange = onChange
        form.reload()
        if !form.window.isVisible { form.window.center() }
        // Put the window on screen without relying on activation, then ask
        // for it; the request may be refused (see init).
        form.window.orderFrontRegardless()
        form.window.makeKey()
        MemoryPanels.activate()
        return form
    }

    func windowWillClose(_ notification: Notification) {
        MemoryPanels.returnActivation(to: host)
        host = nil
        // Release the window after AppKit has finished closing it.
        DispatchQueue.main.async { if Self.shown === self { Self.shown = nil } }
    }

    func reload() {
        runtime.reloadSettings()
        let settings = runtime.settings
        if let index = runtime.schemes.firstIndex(where: { $0.id == settings.scheme }) { scheme.selectItem(at: index) }
        candidateSize.selectItem(at: CandidateSize.allCases.firstIndex(of: settings.candidateSize) ?? 0)
        let selectedAuxiliary = settings.auxiliary ? settings.auxiliaryScheme : nil
        let fallback = selectedAuxiliary == .xiaohe && (try? runtime.engine.auxiliarySource()) == .radicalFallback
        auxiliary.item(at: 2)?.title = fallback ? "小鹤形（未导入，暂用部首）" : "小鹤形"
        auxiliary.selectItem(at: Self.auxiliaryOptions.firstIndex(of: selectedAuxiliary) ?? 0)
        showShapeCodes.state = settings.showShapeCodes ? .on : .off
        showShapeCodes.isEnabled = settings.auxiliary
        punctuation.selectItem(at: PunctuationMode.allCases.firstIndex(of: settings.punctuation) ?? 0)
        punctuationRepeat.state = settings.punctuationRepeat ? .on : .off
        shiftToggle.selectItem(at: Self.shiftOptions.firstIndex { $0.value == settings.shiftToggle } ?? 0)
        pagingArrows.state = settings.pagingArrows ? .on : .off
        pagingMinusEqual.state = settings.pagingMinusEqual ? .on : .off
        pagingBrackets.state = settings.pagingBrackets ? .on : .off
        japanese.state = settings.japanese ? .on : .off
        english.state = settings.english ? .on : .off
        autocorrect.state = settings.autocorrect ? .on : .off
        for (button, group) in zip(fuzzy, Settings.fuzzyGroups) {
            button.state = settings.fuzzy.contains(group) ? .on : .off
        }
    }

    private func update(_ change: (inout Settings) -> Void) {
        runtime.reloadSettings()
        var settings = runtime.settings
        change(&settings)
        runtime.save(settings)
        reload()
        onChange?()
    }

    @objc private func schemeChanged(_ sender: NSPopUpButton) {
        guard runtime.schemes.indices.contains(sender.indexOfSelectedItem) else { return }
        let id = runtime.schemes[sender.indexOfSelectedItem].id
        update { $0.scheme = id }
    }

    @objc private func candidateSizeChanged(_ sender: NSPopUpButton) {
        guard CandidateSize.allCases.indices.contains(sender.indexOfSelectedItem) else { return }
        let size = CandidateSize.allCases[sender.indexOfSelectedItem]
        update { $0.candidateSize = size }
    }

    @objc private func auxiliaryChanged(_ sender: NSPopUpButton) {
        guard Self.auxiliaryOptions.indices.contains(sender.indexOfSelectedItem) else { return }
        let scheme = Self.auxiliaryOptions[sender.indexOfSelectedItem]
        update {
            $0.auxiliary = scheme != nil
            if let scheme { $0.auxiliaryScheme = scheme }
        }
    }

    @objc private func showShapeCodesChanged(_ sender: NSButton) {
        let show = sender.state == .on
        update { if $0.auxiliary { $0.showShapeCodes = show } }
    }

    @objc private func importAuxiliaryClicked(_ sender: NSButton) {
        if AuxiliaryPanels.run(using: runtime) { onChange?() }
        reload()
    }

    @objc private func punctuationChanged(_ sender: NSPopUpButton) {
        guard PunctuationMode.allCases.indices.contains(sender.indexOfSelectedItem) else { return }
        let mode = PunctuationMode.allCases[sender.indexOfSelectedItem]
        update { $0.punctuation = mode }
    }

    @objc private func punctuationRepeatChanged(_ sender: NSButton) {
        let enabled = sender.state == .on
        update { $0.punctuationRepeat = enabled }
    }

    @objc private func shiftToggleChanged(_ sender: NSPopUpButton) {
        guard Self.shiftOptions.indices.contains(sender.indexOfSelectedItem) else { return }
        let option = Self.shiftOptions[sender.indexOfSelectedItem].value
        update { $0.shiftToggle = option }
    }

    @objc private func pagingChanged(_ sender: NSButton) {
        let enabled = sender.state == .on
        update {
            switch sender {
            case pagingArrows: $0.pagingArrows = enabled
            case pagingMinusEqual: $0.pagingMinusEqual = enabled
            default: $0.pagingBrackets = enabled
            }
        }
    }

    @objc private func japaneseChanged(_ sender: NSButton) {
        let enabled = sender.state == .on
        update { $0.japanese = enabled }
    }

    @objc private func englishChanged(_ sender: NSButton) {
        let enabled = sender.state == .on
        update { $0.english = enabled }
    }

    @objc private func autocorrectChanged(_ sender: NSButton) {
        let enabled = sender.state == .on
        update { $0.autocorrect = enabled }
    }

    @objc private func fuzzyChanged(_ sender: NSButton) {
        guard let index = fuzzy.firstIndex(where: { $0 === sender }) else { return }
        let group = Settings.fuzzyGroups[index]
        let enabled = sender.state == .on
        update {
            var groups = Set($0.fuzzy)
            if enabled { groups.insert(group) } else { groups.remove(group) }
            $0.fuzzy = Settings.fuzzyGroups.filter(groups.contains)
        }
    }

    @objc private func allFuzzyClicked(_ sender: NSButton) { update { $0.fuzzy = Settings.fuzzyGroups } }

    @objc private func noFuzzyClicked(_ sender: NSButton) { update { $0.fuzzy = [] } }

    @objc private func guideClicked(_ sender: NSButton) { GuideWindow.show(runtime: runtime, returningTo: nil) }

    @objc private func doneClicked(_ sender: NSButton) { window.close() }

    private func makeContent() -> NSView {
        func label(_ text: String) -> NSTextField { NSTextField(labelWithString: text) }
        func row(_ views: NSView...) -> NSStackView {
            let stack = NSStackView(views: views)
            stack.orientation = .horizontal
            stack.alignment = .firstBaseline
            stack.spacing = 12
            return stack
        }
        let columns = 4
        let fuzzyRows = stride(from: 0, to: fuzzy.count, by: columns).map { start -> [NSView] in
            (start..<start + columns).map { $0 < fuzzy.count ? fuzzy[$0] : NSGridCell.emptyContentView }
        }
        let fuzzyGrid = NSGridView(views: fuzzyRows)
        fuzzyGrid.columnSpacing = 14
        fuzzyGrid.rowSpacing = 6

        let paging = NSGridView(views: zip([pagingArrows, pagingMinusEqual, pagingBrackets], Self.pagingNotes).map {
            let note = label($1)
            note.textColor = .secondaryLabelColor
            return [$0, note]
        })
        paging.rowAlignment = .firstBaseline
        paging.columnSpacing = 12
        paging.rowSpacing = 6

        let grid = NSGridView(views: [
            [label("拼音方案"), scheme],
            [label("候选字号"), candidateSize],
            [label("辅助码"), row(auxiliary, showShapeCodes, importAuxiliary)],
            [label("标点"), row(punctuation, punctuationRepeat)],
            [label("Shift 切换中英文"), shiftToggle],
            [label("翻页"), paging],
            [label("语言"), row(chinese, japanese, english)],
            [label("输入"), autocorrect],
            [label("模糊音"), fuzzyGrid],
            [NSGridCell.emptyContentView, row(allFuzzy, noFuzzy)],
        ])
        grid.column(at: 0).xPlacement = .trailing
        grid.rowAlignment = .firstBaseline
        grid.columnSpacing = 12
        grid.rowSpacing = 12
        // A nested grid has no baseline to share with its label.
        for nested in [paging, fuzzyGrid] {
            guard let row = grid.cell(for: nested)?.row else { continue }
            row.yPlacement = .top
            row.rowAlignment = .none
        }
        grid.setContentCompressionResistancePriority(.required, for: .horizontal)
        grid.setContentCompressionResistancePriority(.required, for: .vertical)

        // 使用指南… on the left, 完成 on the right (M27).
        let buttons = row(guide, NSView(), done)
        let stack = NSStackView(views: [grid, buttons])
        stack.orientation = .vertical
        stack.alignment = .trailing
        stack.spacing = 18
        buttons.widthAnchor.constraint(equalTo: grid.widthAnchor).isActive = true
        return stack
    }
}
