import AppKit
import FusionKit

/// The 使用指南 (M27, the Mac side of T67; user 2026-12-10: 我们的win和mac版能不能
/// 加一点教程进去。例如tab切换语言，箭头翻页等等). The text lives here only: the
/// window, the menu, the first-use hint and the tests read it from here. Each
/// item names the behavior it describes, and `UsageGuideTests` presses those
/// keys through the real controller with an exhaustive switch, so a new item
/// cannot go untested.
///
/// M30 (the Mac side of T69; user: 排版太丑了，修一修, then 要 for the Mac) split
/// it into the same structure as Windows' `guide.rs`: each group has items,
/// footnotes and examples, and each item has a trigger made of tokens, a main
/// text and an optional note.
enum UsageGuide {
    static let title = "融合输入法使用指南"
    static let menuTitle = "使用指南…"
    static let tryLabel = "试一试"
    static var hint: String { ModeHint.guide.rawValue }

    enum Behavior: CaseIterable {
        case lettersCompose, spaceCommitsFirst, digitsSelect, enterCommitsLetters, deleteRemovesKey, escapeCancels
        case tabCyclesLanguages, shiftTogglesEnglish, capsLockTypesLetters
        case previousPage, nextPage
        case punctuationCommitsFirst, controlPeriodToggles, commaCycles, punctuationRepeatToggles
        case partialSelection, deleteUndoesSelection
        case japaneseRomaji, mandarinReadings
        case forgetLearning, auxiliaryCodes, incognito, settingsWindow
    }

    /// A key as printed on a Mac keyboard; drawn as a keycap.
    enum Key: String, CaseIterable {
        case space = "空格", one = "1", nine = "9", returnKey = "Return", delete = "Delete", escape = "Esc"
        case tab = "Tab", shift = "Shift", capsLock = "Caps Lock", control = "Control"
        case left = "←", right = "→", pageUp = "PageUp", pageDown = "PageDown", less = "<", greater = ">"
        case minus = "-", equal = "="
        case period = ".", leftBracket = "["
    }

    /// One piece of a trigger: a keycap, plain words such as 「打字母」, or a gray
    /// connector between keys.
    enum Token: Equatable {
        case key(Key)
        case text(String)
        case join(String)

        static let joins: Set<String> = ["+", "/", "～", "或"]

        var plain: String {
            switch self {
            case .key(let key): key.rawValue
            case .text(let text), .join(let text): text
            }
        }
    }

    /// Keys as the guide shows them and what they give. With `picks`, those
    /// candidates are chosen one after another.
    struct Example: Equatable {
        let keys: String
        let result: String
        var picks: [String] = []

        /// What follows the result, in gray.
        var detail: String {
            picks.isEmpty ? "" : "（先选" + picks.map { "「\($0)」" }.joined(separator: "再选") + "）"
        }

        var text: String { "\(keys) → \(result)\(detail)" }
    }

    struct Item {
        let trigger: [Token]
        let text: String
        let note: String?
        let behavior: Behavior

        init(_ trigger: [Token], _ text: String, _ behavior: Behavior, note: String? = nil) {
            self.trigger = trigger
            self.text = text
            self.note = note
            self.behavior = behavior
        }

        /// The trigger as words, keys by their names; for VoiceOver and the tests.
        var triggerText: String { trigger.map(\.plain).joined(separator: " ") }
    }

    struct Section {
        let title: String
        let items: [Item]
        var footnotes: [String] = []
        var examples: [Example] = []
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
        "直接打字，中日英自动识别。下面是常用的按键，"
            + (keys(scheme) != nil ? "例子按当前方案「\(schemeName)」显示。" : "例子按全拼显示，当前方案「\(schemeName)」的按键不同。")
    }

    static func sections(scheme: String) -> [Section] {
        let chinese = keys(scheme) ?? SchemeKeys(nihao: "nihao", zhongguoren: "zhongguoren", jianniau: "jianniau")
        return [
            Section(title: "打字和选词", items: [
                Item([.text("打字母")], "开始输入", .lettersCompose, note: "拼音带下划线写在光标处，候选在旁边。"),
                Item([.key(.space)], "上屏第一个候选", .spaceCommitsFirst),
                Item([.key(.one), .join("～"), .key(.nine), .join("或"), .text("鼠标点")], "上屏对应编号的候选", .digitsSelect),
                Item([.key(.returnKey)], "上屏原样的字母", .enterCommitsLetters),
                Item([.key(.delete)], "删掉最后一个字母", .deleteRemovesKey),
                Item([.key(.escape)], "取消这次输入", .escapeCancels),
            ], examples: [Example(keys: chinese.nihao, result: "你好"), Example(keys: "nihongo", result: "日本語"),
                          Example(keys: "computer", result: "computer")]),
            Section(title: "切换语言", items: [
                Item([.text("输入时按"), .key(.tab)], "只看一种语言的候选：先只看中文，再按依次只看日语、英文，然后回到中文。",
                     .tabCyclesLanguages, note: "关掉的语言会跳过。再打字或删字，回到自动识别。"),
                Item([.text("单按"), .key(.shift)], "在融合和纯英文之间切换，光标旁显示「中」或「英」。", .shiftTogglesEnglish,
                     note: "输入时按，字母原样上屏。设置里可以改成只用左边或右边的 Shift。"),
                Item([.key(.capsLock)], "打开时字母直接输入，不出候选。", .capsLockTypesLetters),
            ]),
            Section(title: "翻页", items: [
                Item([.key(.left), .join("/"), .key(.pageUp), .join("/"), .key(.less), .join("/"), .key(.minus)],
                     "上一页", .previousPage),
                Item([.key(.right), .join("/"), .key(.pageDown), .join("/"), .key(.greater), .join("/"), .key(.equal)],
                     "下一页", .nextPage),
            ], footnotes: ["只在输入时翻页。< 和 > 就是 Shift + 逗号、句号，没在输入时照常打出《》。",
                           "第一页按 -，仍打日语长音，例如 ko-hi-。",
                           "设置里可以分别关掉方向键、- 和 =、< 和 >，PageUp、PageDown 始终可用。",
                           "笔记本键盘上的 PageUp、PageDown 是 fn + ↑、fn + ↓。"]),
            Section(title: "标点", items: [
                Item([.text("打标点")], "中文、日语句子用全角，英文句子用半角。", .punctuationCommitsFirst,
                     note: "按整句话的语言决定。输入时按标点，先上屏第一个候选，再打出标点。"),
                Item([.key(.control), .join("+"), .key(.period)], "在「跟着语言」和「总是全角」之间切换", .controlPeriodToggles,
                     note: "总是全角时，英文句子也用全角。"),
                Item([.text("连按逗号")], "依次换成「，」「、」「,」", .commaCycles),
                Item([.text("连按其他标点")], "在全角和半角之间换，例如「。」和「.」。", .punctuationRepeatToggles,
                     note: "设置里可以关掉连按。"),
            ]),
            Section(title: "分步选字", items: [
                Item([.text("选只有前几个字的候选")], "后面的拼音接着出候选", .partialSelection),
                Item([.text("选了之后按"), .key(.delete)], "撤销上一步选择", .deleteUndoesSelection),
            ], examples: [Example(keys: chinese.zhongguoren, result: "中国人", picks: ["中国", "人"])]),
            Section(title: "日语", items: [
                Item([.text("打罗马字")], "出日语候选，写法和拼音方案无关。", .japaneseRomaji),
                Item([.text("汉字按中文拼音打，假名打罗马字")], "不会读的汉字也能打出来", .mandarinReadings),
            ], examples: [Example(keys: "tsunami", result: "津波"), Example(keys: "arubaito", result: "アルバイト"),
                          Example(keys: chinese.jianniau, result: "間に合う")]),
            Section(title: "学习和其他", items: [
                Item([.text("有候选时按"), .key(.control), .join("+"), .key(.shift), .join("+"), .key(.one), .join("～"), .key(.nine)],
                     "删掉这个候选的学习记录", .forgetLearning, note: "它不再因为你选过而排在前面。"),
                Item([.text("双拼直接打，全拼先按"), .key(.leftBracket), .text("再打")],
                     "辅助码：拼音后打一两码，同音字里对得上的排到前面。", .auxiliaryCodes, note: "在「设置…」里打开。"),
                Item([.text("菜单「无痕模式」")], "之后不记新的学习记录", .incognito, note: "光标旁会显示「无痕」。"),
                Item([.text("菜单「设置…」")], "拼音方案、候选字号、模糊音、标点、Shift、翻页键都在这里。", .settingsWindow),
            ]),
        ]
    }
}

/// The 使用指南 window. Like the settings window it is a floating panel that
/// does not need activation, because macOS 26 may refuse to bring the input
/// method forward (M13). The page is laid out for the current width and
/// rebuilt when the width, the appearance or the contrast setting changes.
final class GuideWindow: NSObject, NSWindowDelegate {
    private(set) static var shown: GuideWindow?
    static let defaultWidth: CGFloat = 680
    static let minWidth: CGFloat = 440
    private static let maxHeight: CGFloat = 660

    let window: NSPanel
    let done = NSButton(title: "好", target: nil, action: nil)
    private(set) var scheme = ""
    private var schemeName = ""
    private(set) var page: GuidePage?
    /// For the tests and screenshots; nil follows the system setting.
    var highContrastOverride: Bool? { didSet { rebuild(force: true) } }
    private var host: NSRunningApplication?
    private let scroll = NSScrollView()
    private var built: (width: CGFloat, appearance: NSAppearance.Name, highContrast: Bool)?
    private var sized = false
    private var contrastObserver: NSObjectProtocol?
    private var appearanceObservation: NSKeyValueObservation?

    override init() {
        window = NSPanel(contentRect: NSRect(x: 0, y: 0, width: Self.defaultWidth, height: 400),
                         styleMask: [.titled, .closable, .resizable, .nonactivatingPanel],
                         backing: .buffered, defer: true)
        super.init()
        window.title = UsageGuide.title
        window.isReleasedWhenClosed = false
        window.hidesOnDeactivate = false
        window.level = .floating
        window.delegate = self
        window.contentMinSize = NSSize(width: Self.minWidth, height: 240)
        done.keyEquivalent = "\r"
        done.target = self
        done.action = #selector(doneClicked(_:))
        window.contentView = makeContainer()
        contrastObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in self?.rebuild(force: true) }
        appearanceObservation = window.observe(\.effectiveAppearance) { [weak self] _, _ in
            DispatchQueue.main.async { self?.rebuild() }
        }
    }

    deinit {
        if let contrastObserver { NSWorkspace.shared.notificationCenter.removeObserver(contrastObserver) }
    }

    convenience init(runtime: InputMethodRuntime) {
        self.init()
        reload(runtime)
    }

    static var systemHighContrast: Bool {
        let workspace = NSWorkspace.shared
        return workspace.accessibilityDisplayShouldIncreaseContrast || workspace.accessibilityDisplayShouldReduceTransparency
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
        schemeName = name
        rebuild(force: true)
        guard !sized, let page else { return }
        sized = true
        let bar = done.fittingSize.height + 28
        let height = min(page.height + bar, Self.maxHeight)
        window.setContentSize(NSSize(width: window.contentRect(forFrameRect: window.frame).width, height: height))
        rebuild()
    }

    /// Every string the window shows, in order, keycaps by their names; for
    /// the tests.
    var texts: [String] {
        func collect(_ view: NSView) -> [String] {
            ((view as? NSTextField).map { [GuidePage.readable($0.attributedStringValue)] } ?? [])
                + view.subviews.flatMap(collect)
        }
        return page.map { collect($0.view) } ?? []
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

    func windowDidResize(_ notification: Notification) { rebuild() }

    func windowWillClose(_ notification: Notification) {
        MemoryPanels.returnActivation(to: host)
        host = nil
        DispatchQueue.main.async { if Self.shown === self { Self.shown = nil } }
    }

    @objc private func doneClicked(_ sender: NSButton) { window.close() }

    private func rebuild(force: Bool = false) {
        guard !scheme.isEmpty else { return }
        window.contentView?.layoutSubtreeIfNeeded()
        let width = scroll.contentSize.width
        let appearance = window.effectiveAppearance
        let contrast = highContrastOverride ?? Self.systemHighContrast
        if !force, let built, built.width == width, built.appearance == appearance.name, built.highContrast == contrast {
            return
        }
        built = (width, appearance.name, contrast)
        let top = scroll.contentView.bounds.origin.y
        let page = GuidePage(intro: UsageGuide.intro(scheme: scheme, schemeName: schemeName),
                             sections: UsageGuide.sections(scheme: scheme), width: width,
                             appearance: appearance, highContrast: contrast)
        self.page = page
        scroll.documentView = page.view
        let limit = max(0, page.height - scroll.contentSize.height)
        scroll.contentView.scroll(to: NSPoint(x: 0, y: min(top, limit)))
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    private func makeContainer() -> NSView {
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.translatesAutoresizingMaskIntoConstraints = false
        done.translatesAutoresizingMaskIntoConstraints = false
        let container = NSView()
        container.addSubview(scroll)
        container.addSubview(done)
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: container.topAnchor),
            done.topAnchor.constraint(equalTo: scroll.bottomAnchor, constant: 12),
            container.trailingAnchor.constraint(equalTo: done.trailingAnchor, constant: 20),
            container.bottomAnchor.constraint(equalTo: done.bottomAnchor, constant: 16),
        ])
        return container
    }
}

/// The guide laid out for one width (M30). Each group is a card. Rows have
/// two columns, 「怎么按」 and 「会怎样」, or stack when the card is narrow.
final class GuidePage {
    static let margin: CGFloat = 20
    static let cardPadding: CGFloat = 16
    static let columnGap: CGFloat = 16
    /// Below this card inner width the rows stack, as in T69 (520 DIP there;
    /// Mac text is a little smaller).
    static let stackBelow: CGFloat = 460
    static let columnShare: ClosedRange<CGFloat> = 0.30...0.42
    static let exampleSeparator = "\u{3000}\u{3000}"

    private static let body = NSFont.systemFont(ofSize: 13)
    private static let small = NSFont.systemFont(ofSize: 11)
    private static let heading = NSFont.systemFont(ofSize: 14, weight: .semibold)
    private static let capFont = NSFont.systemFont(ofSize: 11, weight: .medium)
    private static let codeFont = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)

    let view: NSView = FlippedView()
    let innerWidth: CGFloat
    let stacked: Bool
    let highContrast: Bool
    /// The 「怎么按」 column; 0 when the rows stack.
    private(set) var triggerWidth: CGFloat = 0
    private(set) var height: CGFloat = 0
    private(set) var keycaps: [KeycapAttachment] = []
    private(set) var exampleBlocks: [RoundedBox] = []
    private let appearance: NSAppearance

    init(intro: String, sections: [UsageGuide.Section], width: CGFloat, appearance: NSAppearance, highContrast: Bool) {
        self.appearance = appearance
        self.highContrast = highContrast
        let content = max(width, GuideWindow.minWidth) - 2 * Self.margin
        innerWidth = content - 2 * Self.cardPadding
        stacked = innerWidth < Self.stackBelow

        let triggers = sections.map { $0.items.map { trigger($0.trigger) } }
        let widest = triggers.joined().map { ceil($0.size().width) + 2 }.max() ?? 0
        if !stacked {
            triggerWidth = min(max(widest, innerWidth * Self.columnShare.lowerBound),
                               innerWidth * Self.columnShare.upperBound).rounded(.down)
        }
        var views: [NSView] = [label(plain(intro, Self.small, .secondaryLabelColor), width: content)]
        for (section, sectionTriggers) in zip(sections, triggers) {
            views.append(card(section, triggers: sectionTriggers))
        }
        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.setCustomSpacing(14, after: views[0])
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: Self.margin),
            stack.topAnchor.constraint(equalTo: view.topAnchor, constant: 16),
        ])
        height = ceil(stack.fittingSize.height) + 32
        view.frame = NSRect(x: 0, y: 0, width: width, height: height)
        view.layoutSubtreeIfNeeded()
    }

    /// The label's text with keycaps by their names and non-breaking spaces
    /// as plain ones.
    static func readable(_ string: NSAttributedString) -> String {
        var text = ""
        string.enumerateAttributes(in: NSRange(location: 0, length: string.length)) { attributes, range, _ in
            if let cap = attributes[.attachment] as? KeycapAttachment {
                text += cap.label
            } else {
                text += string.attributedSubstring(from: range).string
            }
        }
        return text.replacingOccurrences(of: "\u{00A0}", with: " ")
    }

    private func card(_ section: UsageGuide.Section, triggers: [NSAttributedString]) -> NSView {
        let title = label(plain(section.title, Self.heading, .labelColor), width: innerWidth)
        var views: [NSView] = [title]
        for (index, (item, trigger)) in zip(section.items, triggers).enumerated() {
            if index > 0 { views.append(Rule(width: innerWidth)) }
            views.append(row(item, trigger: trigger))
        }
        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.setCustomSpacing(10, after: title)
        if !section.footnotes.isEmpty {
            let notes = label(plain(section.footnotes.joined(separator: "\n"), Self.small, .secondaryLabelColor),
                              width: innerWidth)
            stack.setCustomSpacing(12, after: views[views.count - 1])
            stack.addArrangedSubview(notes)
        }
        if !section.examples.isEmpty {
            let block = examples(section.examples)
            stack.setCustomSpacing(12, after: stack.arrangedSubviews[stack.arrangedSubviews.count - 1])
            stack.addArrangedSubview(block)
        }
        let box = RoundedBox(fill: Palette.card, border: highContrast ? .labelColor : Palette.cardBorder, radius: 10)
        box.embed(stack, horizontal: Self.cardPadding, top: 12, bottom: 14)
        return box
    }

    private func row(_ item: UsageGuide.Item, trigger: NSAttributedString) -> NSView {
        let description = NSMutableAttributedString(attributedString: plain(item.text, Self.body, .labelColor))
        if let note = item.note {
            let style = NSMutableParagraphStyle()
            style.paragraphSpacingBefore = 2
            description.append(NSAttributedString(string: "\n" + note, attributes: [
                .font: Self.small, .foregroundColor: NSColor.secondaryLabelColor, .paragraphStyle: style,
            ]))
        }
        if stacked {
            let stack = NSStackView(views: [label(trigger, width: innerWidth), label(description, width: innerWidth)])
            stack.orientation = .vertical
            stack.alignment = .leading
            stack.spacing = 4
            return stack
        }
        let grid = NSGridView(views: [[label(trigger, width: triggerWidth),
                                       label(description, width: innerWidth - triggerWidth - Self.columnGap)]])
        grid.rowAlignment = .firstBaseline
        grid.columnSpacing = Self.columnGap
        return grid
    }

    private func examples(_ examples: [UsageGuide.Example]) -> NSView {
        let line = NSMutableAttributedString()
        for (index, example) in examples.enumerated() {
            if index > 0 { line.append(plain(Self.exampleSeparator, Self.body, .labelColor)) }
            line.append(keycap(example.keys, font: Self.codeFont))
            line.append(plain("\u{00A0}→\u{00A0}", Self.body, .secondaryLabelColor))
            line.append(plain(example.result, Self.body, .labelColor))
            if !example.detail.isEmpty { line.append(plain(example.detail, Self.small, .secondaryLabelColor)) }
        }
        let tag = label(plain(UsageGuide.tryLabel, Self.small, .secondaryLabelColor),
                        width: ceil(plain(UsageGuide.tryLabel, Self.small, .labelColor).size().width) + 2)
        let padding: CGFloat = 12
        let width = innerWidth - 2 * padding - tag.fittingSize.width - 10
        let grid = NSGridView(views: [[tag, label(line, width: width)]])
        grid.rowAlignment = .firstBaseline
        grid.columnSpacing = 10
        let box = RoundedBox(fill: highContrast ? nil : Palette.example,
                             border: highContrast ? .labelColor : nil, radius: 8)
        box.embed(grid, horizontal: padding, top: 9, bottom: 9)
        box.widthAnchor.constraint(equalToConstant: innerWidth).isActive = true
        exampleBlocks.append(box)
        return box
    }

    private func trigger(_ tokens: [UsageGuide.Token]) -> NSAttributedString {
        let text = NSMutableAttributedString()
        for (index, token) in tokens.enumerated() {
            if index > 0 { text.append(plain(" ", Self.body, .labelColor)) }
            switch token {
            case .key(let key): text.append(keycap(key.rawValue, font: Self.capFont))
            case .text(let words): text.append(plain(words, Self.body, .labelColor))
            case .join(let join): text.append(plain(join, Self.body, .secondaryLabelColor))
            }
        }
        return text
    }

    private func keycap(_ name: String, font: NSFont) -> NSAttributedString {
        let cap = KeycapAttachment(label: name, font: font, lineFont: Self.body,
                                   appearance: appearance, outlined: highContrast)
        keycaps.append(cap)
        let text = NSMutableAttributedString(attachment: cap)
        text.addAttribute(.font, value: Self.body, range: NSRange(location: 0, length: text.length))
        return text
    }

    private func plain(_ text: String, _ font: NSFont, _ color: NSColor) -> NSAttributedString {
        NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])
    }

    private func label(_ text: NSAttributedString, width: CGFloat) -> NSTextField {
        let field = NSTextField(labelWithAttributedString: text)
        field.lineBreakMode = .byWordWrapping
        field.maximumNumberOfLines = 0
        field.cell?.wraps = true
        field.cell?.isScrollable = false
        field.preferredMaxLayoutWidth = width
        field.widthAnchor.constraint(equalToConstant: width).isActive = true
        field.setAccessibilityLabel(Self.readable(text))
        return field
    }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// Colors for the cards, keycaps and example blocks, light and dark.
private enum Palette {
    private static func pick(_ light: NSColor, _ dark: NSColor) -> NSColor {
        NSColor(name: nil) { $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light }
    }

    static let card = pick(NSColor(white: 1, alpha: 0.75), NSColor(white: 1, alpha: 0.055))
    static let cardBorder = pick(NSColor(white: 0, alpha: 0.07), NSColor(white: 1, alpha: 0.07))
    static let rule = pick(NSColor(white: 0, alpha: 0.08), NSColor(white: 1, alpha: 0.09))
    static let capFill = pick(NSColor(white: 0, alpha: 0.045), NSColor(white: 1, alpha: 0.10))
    static let capBorder = pick(NSColor(white: 0, alpha: 0.18), NSColor(white: 1, alpha: 0.20))
    static var example: NSColor {
        pick(NSColor.controlAccentColor.withAlphaComponent(0.10), NSColor.controlAccentColor.withAlphaComponent(0.15))
    }
}

/// A rounded rectangle drawn in `draw(_:)`, so it shows in offscreen
/// renderings too, with its content inset.
final class RoundedBox: NSView {
    let fill: NSColor?
    let border: NSColor?
    private let radius: CGFloat

    init(fill: NSColor?, border: NSColor?, radius: CGFloat) {
        self.fill = fill
        self.border = border
        self.radius = radius
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
    }

    required init?(coder: NSCoder) { nil }

    func embed(_ content: NSView, horizontal: CGFloat, top: CGFloat, bottom: CGFloat) {
        content.translatesAutoresizingMaskIntoConstraints = false
        addSubview(content)
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: leadingAnchor, constant: horizontal),
            trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: horizontal),
            content.topAnchor.constraint(equalTo: topAnchor, constant: top),
            bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: bottom),
        ])
    }

    override func draw(_ dirtyRect: NSRect) {
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: radius, yRadius: radius)
        if let fill {
            fill.setFill()
            path.fill()
        }
        if let border {
            border.setStroke()
            path.lineWidth = 1
            path.stroke()
        }
    }
}

/// A faint line between the rows of a card.
private final class Rule: NSView {
    init(width: CGFloat) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: width).isActive = true
        heightAnchor.constraint(equalToConstant: 1).isActive = true
    }

    required init?(coder: NSCoder) { nil }

    override func draw(_ dirtyRect: NSRect) {
        // `fill()` would copy the translucent color over the card.
        Palette.rule.setFill()
        bounds.fill(using: .sourceOver)
    }
}

/// A key drawn as a small rounded keycap inside a line of text. Single
/// characters get at least a square. With `outlined` (增强对比度 or 降低透明度)
/// it is only a border in the text color.
final class KeycapAttachment: NSTextAttachment {
    let label: String
    let outlined: Bool

    init(label: String, font: NSFont, lineFont: NSFont, appearance: NSAppearance, outlined: Bool) {
        self.label = label
        self.outlined = outlined
        super.init(data: nil, ofType: nil)
        let measure = NSAttributedString(string: label, attributes: [.font: font])
        let textSize = measure.size()
        let height = ceil(textSize.height) + 5
        let width = max(height, ceil(textSize.width) + 12)
        let image = NSImage(size: NSSize(width: width, height: height), flipped: false) { rect in
            appearance.performAsCurrentDrawingAppearance {
                let path = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 4, yRadius: 4)
                if !outlined {
                    Palette.capFill.setFill()
                    path.fill()
                }
                (outlined ? NSColor.labelColor : Palette.capBorder).setStroke()
                path.lineWidth = 1
                path.stroke()
                // Center the capital letters; `draw(at:)` puts the
                // descender at the point.
                NSAttributedString(string: label, attributes: [.font: font, .foregroundColor: NSColor.labelColor])
                    .draw(at: NSPoint(x: (rect.width - textSize.width) / 2,
                                      y: ((rect.height - font.capHeight) / 2 + font.descender).rounded()))
            }
            return true
        }
        image.accessibilityDescription = label
        self.image = image
        // Center the cap on the middle of the line's lowercase letters.
        bounds = CGRect(x: 0, y: (lineFont.xHeight / 2 - height / 2).rounded(), width: width, height: height)
    }

    required init?(coder: NSCoder) { nil }
}
