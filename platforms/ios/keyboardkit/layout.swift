import CoreGraphics
import Foundation
import FusionKit

public struct KeyFrame: Equatable {
    public let key: KeyboardKey
    public let label: String
    public let hit: CGRect
    public let cap: CGRect

    public var showsBubble: Bool {
        switch key {
        case .letter, .digit, .symbol, .comma: return true
        default: return false
        }
    }
}

public struct KeyboardLayout {
    public static let barHeight: CGFloat = 48

    private static func characterRows(for panel: KeyboardPanel) -> [String] {
        switch panel {
        case .letters: return []
        case .numbers: return ["1234567890", "-/:;()$&@\"", ".。,?!'"]
        case .symbols: return ["[]{}#%^*+=", "_\\|~<>€£¥•", "°…¿¡`"]
        }
    }

    /// The keys that commit what the sentence calls for. Both periods always type themselves (M35).
    static func punctuationKeys(on panel: KeyboardPanel) -> [Unicode.Scalar] {
        characterRows(for: panel).flatMap { $0.unicodeScalars.filter { $0 != "." && Key(character: $0).isPunctuation } }
    }

    public static func height(compactHeight: Bool) -> CGFloat {
        // Portrait uses the measured ~54 pt row pitch. Keep the existing
        // compact-to-portrait height ratio, rounded to whole points.
        compactHeight ? 208 : 263
    }

    public static func fittingSize(width: CGFloat, compactHeight: Bool) -> CGSize {
        CGSize(width: width, height: height(compactHeight: compactHeight))
    }

    public let bounds: CGRect
    public let panel: KeyboardPanel
    public let keys: [KeyFrame]
    public let keyArea: CGRect

    public init(size: CGSize, state: KeyState, english: Bool, globe: Bool, returnTitle: String, comma: String,
                scheme: String = "quanpin", punctuationTitles: [Unicode.Scalar: String] = [:]) {
        bounds = CGRect(origin: .zero, size: size)
        panel = state.panel
        let width = min(size.width, 840)
        let rail = (size.width - width) / 2
        let bar = Self.barHeight
        let area = CGRect(x: 0, y: bar, width: size.width, height: max(0, size.height - bar))
        keyArea = area
        let rowHeight = area.height / 4

        let unit = (width - 8) / 10
        let rowGap: CGFloat = rowHeight < 44 ? 3 : 5
        func row(_ entries: [(KeyboardKey, String, CGFloat)], at index: Int) -> [KeyFrame] {
            let total = entries.reduce(0) { $0 + $1.2 } * unit
            var left = rail + (width - total) / 2
            let top = bar + CGFloat(index) * rowHeight
            let bottom = index == 3 ? area.maxY : bar + CGFloat(index + 1) * rowHeight
            return entries.enumerated().map { offset, entry in
                let (key, label, weight) = entry
                let slot = CGRect(x: left, y: top, width: weight * unit, height: rowHeight)
                let hitLeft = offset == 0 ? area.minX : left
                left += slot.width
                let hitRight = offset == entries.count - 1 ? area.maxX : left
                let hit = CGRect(x: hitLeft, y: top, width: hitRight - hitLeft, height: bottom - top)
                return KeyFrame(key: key, label: label, hit: hit, cap: slot.insetBy(dx: 3.25, dy: rowGap))
            }
        }

        func letters(_ row: String) -> [(KeyboardKey, String, CGFloat)] {
            row.unicodeScalars.map { letter in
                let label = state.shift == .lower ? String(letter) : String(letter).uppercased()
                return (.letter(letter), label, 1)
            }
        }

        func symbols(_ row: String) -> [(KeyboardKey, String, CGFloat)] {
            row.unicodeScalars.map { scalar in
                // The half-width period is written as it is, like a digit.
                let literal = scalar == "." || (48...57).contains(scalar.value)
                let key: KeyboardKey = literal ? .digit(scalar) : .symbol(scalar)
                return (key, punctuationTitles[scalar] ?? String(scalar), 1)
            }
        }

        var frames: [KeyFrame]
        switch state.panel {
        case .letters:
            let shift = state.shift == .locked ? "⇪" : "⇧"
            frames = row(letters("qwertyuiop"), at: 0)
            // Microsoft Shuangpin types the ing final on ";", so its letters panel
            // gets a tenth home-row key, as the system and Sogou keyboards do.
            frames += row(letters(scheme == "weiruan" ? "asdfghjkl;" : "asdfghjkl"), at: 1)
            frames += row([(.shift, shift, 1.5)] + letters("zxcvbnm") + [(.backspace, "⌫", 1.5)], at: 2)
        case .numbers, .symbols:
            let numbers = state.panel == .numbers
            let rows = Self.characterRows(for: state.panel)
            frames = row(symbols(rows[0]), at: 0)
            frames += row(symbols(rows[1]), at: 1)
            // Wider punctuation keys fill the row edge to edge, as on the system keyboard.
            frames += row([(.more, numbers ? "#+=" : "123", 1.5)]
                          + symbols(rows[2]).map { ($0.0, $0.1, 7 / CGFloat(rows[2].count)) }
                          + [(.backspace, "⌫", 1.5)], at: 2)
        }
        let first: (KeyboardKey, String, CGFloat) = state.panel == .letters ? (.numbers, "123", 1.28) : (.alphabet, "拼音", 1.28)
        var bottom = [first]
        if globe { bottom.append((.globe, "", 1.04)) }
        let spaceMark: String
        switch scheme {
        case "xiaohe": spaceMark = "鹤"
        case "weiruan": spaceMark = "微"
        default: spaceMark = "拼"
        }
        bottom += [
            (.english, english ? "英" : "中", 1.14),
            (.space, english ? "" : spaceMark, globe ? 3.72 : 4.76),
            (.comma, comma, 0.88),
            (.enter, returnTitle, 1.94),
        ]
        keys = frames + row(bottom, at: 3)
    }

    public func frame(at point: CGPoint) -> KeyFrame? {
        keys.first { $0.hit.contains(point) }
    }

    public func bubble(for key: KeyFrame) -> CGRect {
        let width = max(46, key.cap.width + 22)
        let left = min(max(3, key.cap.midX - width / 2), bounds.width - width - 3)
        return CGRect(x: left, y: max(2, key.cap.minY - 46), width: width, height: 43)
    }

    public func pressBounds(for key: KeyFrame) -> CGRect {
        (key.showsBubble ? key.cap.union(bubble(for: key)) : key.cap)
            .insetBy(dx: -2, dy: -3).intersection(bounds)
    }

    public func punctuationBounds(for choices: [KeyFrame]) -> CGRect {
        guard let first = choices.first, let last = choices.last else { return .null }
        return first.hit.union(last.hit).insetBy(dx: -3, dy: -4).intersection(bounds)
    }

    public func punctuationChoices(for key: KeyFrame, english: Bool) -> [KeyFrame] {
        let scalars = (english ? " .?!;:'" : " 。？！、；：").unicodeScalars.dropFirst()
        let width = min(44, (bounds.width - 8) / CGFloat(scalars.count))
        let left = min(max(4, key.cap.midX - width / 2), bounds.width - CGFloat(scalars.count) * width - 4)
        return scalars.enumerated().map { index, scalar in
            let hit = CGRect(x: left + CGFloat(index) * width, y: key.cap.minY - 49, width: width, height: 44)
            return KeyFrame(key: .symbol(scalar), label: String(scalar), hit: hit, cap: hit.insetBy(dx: 2, dy: 2))
        }
    }
}

public struct KeyAreaStyle: Equatable {
    public let size: CGSize
    public let scale: CGFloat
    public let dark: Bool
    private let shift: ShiftState
    private let panel: KeyboardPanel
    private let english: Bool
    private let globe: Bool
    private let returnTitle: String
    private let scheme: String

    public init(size: CGSize, scale: CGFloat, dark: Bool, state: KeyState, english: Bool,
                globe: Bool, returnTitle: String, scheme: String = "quanpin") {
        self.size = size
        self.scale = scale
        self.dark = dark
        shift = state.shift
        panel = state.panel
        self.english = english
        self.globe = globe
        self.returnTitle = returnTitle
        self.scheme = scheme
    }
}

public struct KeyboardAppearance {
    public private(set) var dark = false
    private var systemDark: Bool?
    private var hostDark: Bool?

    public init() {}

    public mutating func update(systemDark: Bool, hostDark: Bool?) {
        if hostDark != self.hostDark || self.systemDark == nil {
            dark = hostDark ?? systemDark
        } else if systemDark != self.systemDark {
            // The proxy may still report its old appearance during a system change.
            dark = systemDark
        }
        self.systemDark = systemDark
        self.hostDark = hostDark
    }
}

public enum KeyboardOverlay: Equatable {
    case keys, candidates
}

public enum BarAction: Equatable {
    case expand, filter(Language)
}

public struct BarButton {
    public let action: BarAction
    public let title: String
    public let rect: CGRect
    public let enabled: Bool

    init(_ action: BarAction, _ title: String, _ rect: CGRect, enabled: Bool = true) {
        self.action = action
        self.title = title
        self.rect = rect
        self.enabled = enabled
    }
}

public struct BarLayout {
    public let expand: BarButton?
    public let content: CGRect

    public init(width: CGFloat, hasCandidates: Bool, overlay: KeyboardOverlay) {
        let height = KeyboardLayout.barHeight
        let trailing = CGRect(x: width - 44, y: 0, width: 44, height: height)
        expand = hasCandidates ? BarButton(.expand, overlay == .candidates ? "收起候选" : "展开候选", trailing) : nil
        content = CGRect(x: 7, y: 6, width: max(0, width - (hasCandidates ? 53 : 14)), height: height - 8)
    }
}

public struct CandidatePanelLayout {
    public let list: CGRect
    public let filters: [BarButton]
    public let selected: Language

    public init(area: CGRect, selected: Language, active: Bool, japanese: Bool, english: Bool) {
        let railWidth: CGFloat = 44
        list = CGRect(x: area.minX + 7, y: area.minY, width: max(0, area.width - railWidth - 14), height: area.height)
        self.selected = selected
        let height = min(37, max(0, (area.height - 16) / 4))
        filters = [(Language.auto, "全", true), (.chinese, "中", active), (.japanese, "日", active && japanese),
                   (.english, "英", active && english)].enumerated().map { index, item in
            let frame = CGRect(x: area.maxX - railWidth, y: area.minY + 8 + CGFloat(index) * height,
                               width: railWidth - 4, height: height)
            return BarButton(.filter(item.0), item.1, frame, enabled: item.2)
        }
    }
}
