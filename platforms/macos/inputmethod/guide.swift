import AppKit
import FusionKit

/// The 使用指南 (M27, the Mac side of T67; user 2026-12-10: 我们的win和mac版能不能
/// 加一点教程进去。例如tab切换语言，箭头翻页等等). The text lives here only: the
/// window, the menu, the first-use hint and the tests read it from here. Each
/// item names the behavior it describes, and `UsageGuideTests` presses those
/// keys through the real controller with an exhaustive switch, so a new item
/// cannot go untested.
enum UsageGuide {
    static let title = "融合输入法使用指南"
    static let menuTitle = "使用指南…"
    static var hint: String { ModeHint.guide.rawValue }

    enum Behavior: CaseIterable {
        case lettersCompose, spaceCommitsFirst, digitsSelect, enterCommitsLetters, deleteRemovesKey, escapeCancels
        case tabCyclesLanguages, shiftTogglesEnglish, capsLockTypesLetters
        case arrowsPage, pageKeysPage, angleBracketsPage
        case punctuationCommitsFirst, controlPeriodToggles, commaCycles, punctuationRepeatToggles
        case partialSelection, deleteUndoesSelection
        case japaneseRomaji, mandarinReadings
        case forgetLearning, auxiliaryCodes, incognito, settingsWindow
    }

    /// Keys as the guide shows them and what they give. With `picks`, those
    /// candidates are chosen one after another.
    struct Example: Equatable {
        let keys: String
        let result: String
        var picks: [String] = []

        var text: String {
            guard !picks.isEmpty else { return "\(keys) → \(result)" }
            return "\(keys) 先选" + picks.map { "「\($0)」" }.joined(separator: "再选")
        }
    }

    struct Item {
        let keys: String
        let text: String
        let behavior: Behavior
        var examples: [Example] = []

        /// The text with its examples, as the window shows it.
        var fullText: String {
            examples.isEmpty ? text : text + "例如 " + examples.map(\.text).joined(separator: "，") + "。"
        }
    }

    struct Section {
        let title: String
        let items: [Item]
    }

    /// Chinese example keys in the three main schemes, checked on the full
    /// dictionary by `testGuideExamplesWithFullDictionary`. Japanese romaji
    /// and English words are the same in every scheme.
    private struct SchemeKeys {
        let nihao: String
        let zhongguoren: String
        let jianniau: String
    }

    private static func keys(_ scheme: String) -> SchemeKeys? {
        switch scheme {
        case "quanpin": return SchemeKeys(nihao: "nihao", zhongguoren: "zhongguoren", jianniau: "jianniau")
        case "xiaohe": return SchemeKeys(nihao: "nihc", zhongguoren: "vsgorf", jianniau: "jmniau")
        case "weiruan": return SchemeKeys(nihao: "nihk", zhongguoren: "vsgorf", jianniau: "jmniau")
        default: return nil
        }
    }

    static let exampleSchemes = ["quanpin", "xiaohe", "weiruan"]

    static func intro(scheme: String, schemeName: String) -> String {
        "直接打字就行：中文、日语、英文会自动识别，不用来回切换。下面是常用的按键。"
            + (keys(scheme) != nil ? "例子按现在的「\(schemeName)」写。" : "例子按全拼写，现在的「\(schemeName)」按键不同。")
    }

    static func sections(scheme: String) -> [Section] {
        let chinese = keys(scheme) ?? SchemeKeys(nihao: "nihao", zhongguoren: "zhongguoren", jianniau: "jianniau")
        return [
            Section(title: "打字和选词", items: [
                Item(keys: "字母", text: "开始输入。拼音带下划线写在光标处，候选在旁边。", behavior: .lettersCompose,
                     examples: [Example(keys: chinese.nihao, result: "你好"), Example(keys: "nihongo", result: "日本語"),
                                Example(keys: "computer", result: "computer")]),
                Item(keys: "空格", text: "上屏第一个候选。", behavior: .spaceCommitsFirst),
                Item(keys: "1～9", text: "上屏对应编号的候选，也可以用鼠标点。", behavior: .digitsSelect),
                Item(keys: "回车", text: "上屏原样的字母。", behavior: .enterCommitsLetters),
                Item(keys: "Delete", text: "删掉最后一个字母。", behavior: .deleteRemovesKey),
                Item(keys: "Esc", text: "取消这次输入。", behavior: .escapeCancels),
            ]),
            Section(title: "切换语言", items: [
                Item(keys: "Tab", text: "输入时只看一种语言的候选：第一次按只看中文，再按依次只看日语、英文，然后回到中文。"
                        + "关掉的语言会跳过。再打字或删字，回到自动识别。", behavior: .tabCyclesLanguages),
                Item(keys: "单按 Shift", text: "在融合和纯英文之间切换，光标旁会显示「中」或「英」。输入时按，字母原样上屏。"
                        + "设置里可以改成只用左边或右边的 Shift。", behavior: .shiftTogglesEnglish),
                Item(keys: "大写锁定", text: "打开时字母直接输入，不出候选。", behavior: .capsLockTypesLetters),
            ]),
            Section(title: "翻页", items: [
                Item(keys: "← →", text: "输入时翻到上一页、下一页。", behavior: .arrowsPage),
                Item(keys: "PageUp PageDown", text: "同 ← →。笔记本键盘上是 fn + ↑、fn + ↓。", behavior: .pageKeysPage),
                Item(keys: "< >", text: "输入时也能翻页，就是 Shift + 逗号、句号。没在输入时照常打出《》。",
                     behavior: .angleBracketsPage),
            ]),
            Section(title: "标点", items: [
                Item(keys: "标点键", text: "默认出全角标点。输入时按标点，先上屏第一个候选，再打出标点。",
                     behavior: .punctuationCommitsFirst),
                Item(keys: "Control + .", text: "在「总是全角」和「跟着语言」之间切换。跟着语言时，英文后面出半角标点。",
                     behavior: .controlPeriodToggles),
                Item(keys: "连按逗号", text: "刚打出的逗号依次换成「，」「、」「,」。", behavior: .commaCycles),
                Item(keys: "连按其他标点", text: "在全角和半角之间换，例如「。」和「.」。设置里可以关掉连按。",
                     behavior: .punctuationRepeatToggles),
            ]),
            Section(title: "分步选字", items: [
                Item(keys: "选前半段", text: "候选只有前面几个字时，选了它，后面的拼音接着出候选。", behavior: .partialSelection,
                     examples: [Example(keys: chinese.zhongguoren, result: "中国人", picks: ["中国", "人"])]),
                Item(keys: "Delete", text: "选了前半段之后按，撤销上一步选择。", behavior: .deleteUndoesSelection),
            ]),
            Section(title: "日语", items: [
                Item(keys: "罗马字", text: "日语照罗马字打，和拼音方案无关。", behavior: .japaneseRomaji,
                     examples: [Example(keys: "tsunami", result: "津波"), Example(keys: "arubaito", result: "アルバイト")]),
                Item(keys: "中文读音", text: "不会读的汉字按中文拼音打，后面的假名照常打罗马字。", behavior: .mandarinReadings,
                     examples: [Example(keys: chinese.jianniau, result: "間に合う")]),
            ]),
            Section(title: "学习和其他", items: [
                Item(keys: "Control + Shift + 1～9", text: "删掉这个候选的学习记录，它不再因为你选过而排在前面。",
                     behavior: .forgetLearning),
                Item(keys: "辅助码", text: "在「设置…」里打开。全拼在拼音后按 [ 再打一两个辅助码，双拼在拼音后直接打，"
                        + "同音字里对得上的排到前面。", behavior: .auxiliaryCodes),
                Item(keys: "无痕模式", text: "在菜单里打开，之后不记新的学习记录，光标旁会显示「无痕」。", behavior: .incognito),
                Item(keys: "设置…", text: "拼音方案、候选字号、模糊音、标点、Shift 都在菜单的「设置…」里。",
                     behavior: .settingsWindow),
            ]),
        ]
    }
}

/// The 使用指南 window. Like the settings window it is a floating panel that
/// does not need activation, because macOS 26 may refuse to bring the input
/// method forward (M13).
final class GuideWindow: NSObject, NSWindowDelegate {
    private(set) static var shown: GuideWindow?
    private static let width: CGFloat = 560
    private static let maxHeight: CGFloat = 640

    let window: NSPanel
    let done = NSButton(title: "好", target: nil, action: nil)
    private(set) var scheme = ""
    private var host: NSRunningApplication?

    override init() {
        window = NSPanel(contentRect: .zero, styleMask: [.titled, .closable, .resizable, .nonactivatingPanel],
                         backing: .buffered, defer: true)
        super.init()
        window.title = UsageGuide.title
        window.isReleasedWhenClosed = false
        window.hidesOnDeactivate = false
        window.level = .floating
        window.delegate = self
        done.keyEquivalent = "\r"
        done.target = self
        done.action = #selector(doneClicked(_:))
    }

    convenience init(runtime: InputMethodRuntime) {
        self.init()
        reload(runtime)
    }

    /// Rebuild the text for the current scheme.
    func reload(_ runtime: InputMethodRuntime) {
        let id = runtime.settings.scheme
        reload(scheme: id, schemeName: runtime.schemes.first { $0.id == id }?.name ?? id)
    }

    /// Rebuild the text for `id`; also used before the input method is
    /// installed, when there is no runtime (M28).
    func reload(scheme id: String, schemeName name: String) {
        guard id != scheme else { return }
        scheme = id
        let content = Self.makeContent(intro: UsageGuide.intro(scheme: id, schemeName: name),
                                       sections: UsageGuide.sections(scheme: id), done: done)
        window.contentView = content.view
        window.setContentSize(NSSize(width: Self.width, height: min(content.height, Self.maxHeight)))
        window.contentMinSize = NSSize(width: Self.width, height: 240)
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
    static func show(runtime: InputMethodRuntime, returningTo host: NSRunningApplication?) -> GuideWindow {
        runtime.reloadSettings()
        let id = runtime.settings.scheme
        return show(scheme: id, schemeName: runtime.schemes.first { $0.id == id }?.name ?? id, returningTo: host)
    }

    @discardableResult
    static func show(scheme: String, schemeName: String, returningTo host: NSRunningApplication?) -> GuideWindow {
        let guide = shown ?? GuideWindow()
        shown = guide
        if let host, host != NSRunningApplication.current { guide.host = host }
        guide.reload(scheme: scheme, schemeName: schemeName)
        if !guide.window.isVisible { guide.window.center() }
        guide.window.orderFrontRegardless()
        guide.window.makeKey()
        MemoryPanels.activate()
        return guide
    }

    func windowWillClose(_ notification: Notification) {
        MemoryPanels.returnActivation(to: host)
        host = nil
        DispatchQueue.main.async { if Self.shown === self { Self.shown = nil } }
    }

    @objc private func doneClicked(_ sender: NSButton) { window.close() }

    private final class FlippedView: NSView {
        override var isFlipped: Bool { true }
    }

    private static func makeContent(intro: String, sections: [UsageGuide.Section],
                                    done: NSButton) -> (view: NSView, height: CGFloat) {
        let margin: CGFloat = 24
        let keyWidth: CGFloat = 150
        let textWidth = width - 2 * margin - keyWidth - 14
        func label(_ text: String, width: CGFloat, font: NSFont) -> NSTextField {
            let field = NSTextField(wrappingLabelWithString: text)
            field.font = font
            field.preferredMaxLayoutWidth = width
            field.isSelectable = true
            field.widthAnchor.constraint(equalToConstant: width).isActive = true
            return field
        }

        var views: [NSView] = [label(intro, width: width - 2 * margin, font: .systemFont(ofSize: 13))]
        for section in sections {
            let title = label(section.title, width: width - 2 * margin, font: .boldSystemFont(ofSize: 15))
            let rows = section.items.map { item -> [NSView] in
                [label(item.keys, width: keyWidth, font: .systemFont(ofSize: 13, weight: .semibold)),
                 label(item.fullText, width: textWidth, font: .systemFont(ofSize: 13))]
            }
            let grid = NSGridView(views: rows)
            grid.rowAlignment = .firstBaseline
            grid.columnSpacing = 14
            grid.rowSpacing = 8
            let block = NSStackView(views: [title, grid])
            block.orientation = .vertical
            block.alignment = .leading
            block.spacing = 8
            views.append(block)
        }
        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 20
        stack.translatesAutoresizingMaskIntoConstraints = false

        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(stack)
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.documentView = document
        scroll.translatesAutoresizingMaskIntoConstraints = false

        done.translatesAutoresizingMaskIntoConstraints = false
        let container = NSView()
        container.addSubview(scroll)
        container.addSubview(done)
        let clip = scroll.contentView
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: document.leadingAnchor, constant: margin),
            stack.topAnchor.constraint(equalTo: document.topAnchor, constant: 20),
            document.bottomAnchor.constraint(equalTo: stack.bottomAnchor, constant: 12),
            document.leadingAnchor.constraint(equalTo: clip.leadingAnchor),
            document.topAnchor.constraint(equalTo: clip.topAnchor),
            document.widthAnchor.constraint(equalTo: clip.widthAnchor),
            scroll.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: container.topAnchor),
            done.topAnchor.constraint(equalTo: scroll.bottomAnchor, constant: 12),
            container.trailingAnchor.constraint(equalTo: done.trailingAnchor, constant: 20),
            container.bottomAnchor.constraint(equalTo: done.bottomAnchor, constant: 16),
        ])
        let height = stack.fittingSize.height + 32 + done.fittingSize.height + 28
        return (container, ceil(height))
    }
}
