import AppKit
import CoreText
import FusionKit

struct CandidatePalette {
    let dark: Bool
    let accent: CGColor

    // Window rendering supplies the current system accent. Headless previews
    // use the matching blue accent for each appearance.
    init(dark: Bool, accent: CGColor? = nil) {
        self.dark = dark
        self.accent = accent ?? (dark ? Self.color(0.29, 0.60, 1) : Self.color(0.0, 0.37, 0.87))
    }

    var background: CGColor { dark ? Self.color(0.13, 0.14, 0.16) : Self.color(0.99, 0.99, 1) }
    var border: CGColor { dark ? Self.color(1, 1, 1, 0.15) : Self.color(0.12, 0.17, 0.23, 0.18) }
    var text: CGColor { dark ? Self.color(0.94, 0.95, 0.98) : Self.color(0.11, 0.14, 0.19) }
    var muted: CGColor { dark ? Self.color(0.69, 0.72, 0.77) : Self.color(0.34, 0.39, 0.46) }
    var warning: CGColor { dark ? Self.color(1, 0.55, 0.53) : Self.color(0.74, 0.12, 0.14) }
    var disabled: CGColor { dark ? Self.color(0.47, 0.49, 0.54) : Self.color(0.57, 0.61, 0.66) }
    var hover: CGColor { dark ? Self.color(1, 1, 1, 0.09) : Self.color(0.13, 0.25, 0.40, 0.08) }

    static func color(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1) -> CGColor {
        CGColor(red: r, green: g, blue: b, alpha: a)
    }
}

enum CandidateKeyAction {
    case session(Key, subpage: Int)
    case showSubpage(Int)
    case ignore
}

extension Key {
    var angleBracketPagingKey: Key {
        let direction: Kind
        switch scalar {
        case "<": direction = .left
        case ">": direction = .right
        default: return self
        }
        guard modifiers.intersection([.control, .option, .command]).isEmpty else { return self }
        // Shift produces the character on common keyboard layouts.
        return Key(direction, modifiers: modifiers.subtracting(.shift))
    }
}

enum ModeHint: String {
    case english = "英"
    case fusion = "中"
    case incognito = "无痕"
    case memory = "记忆"
    case unsaved = "学习记录未保存"
    /// Shown once after a fresh install (M27); the text is `UsageGuide.hint`.
    case guide = "组字时按 Tab 切换中日英 · 菜单里有使用指南"

    /// The one-time guide hint is a sentence, so it stays long enough to read.
    var duration: TimeInterval { self == .guide ? 6 : 0.8 }
}

struct CandidateLayout {
    struct Cell {
        let frame: CGRect
        let text: CTLine
        let textX: CGFloat
        let textScale: CGFloat
        let noteX: CGFloat
        let visibleNote: CTLine?
    }

    let size: CGSize
    let cells: [Cell]
    let range: Range<Int>
    let subpage: Int
    let subpageCount: Int
    let page: CandidatePage
    let scale: CGFloat
    let numberScale: CGFloat
    let inset: CGFloat
    let cellInset: CGFloat
    let headerCenter: CGFloat
    /// M18: cells put their note on a second line under the candidate.
    let twoLines: Bool
    /// M18b: the note line's center, measured up from the cell's bottom edge.
    let noteCenter: CGFloat
    let isComposing: Bool
    let isPredicting: Bool
    let isCompositionFull: Bool
    let headerText: String
    let incognito: Bool
    let memoryWarning: Bool

    var hasPrevious: Bool { subpage > 0 || page.hasPrevious }
    var hasNext: Bool { subpage + 1 < subpageCount || page.hasNext }
    var pageLabel: String? {
        subpageCount > 1 ? "\(page.index + 1)·\(subpage + 1)" : page.label
    }

    func candidateIndex(forSlot slot: Int) -> Int? {
        (0..<range.count).contains(slot) ? range.lowerBound + slot : nil
    }

    func action(for input: Key) -> CandidateKeyAction {
        let key = isComposing ? input.angleBracketPagingKey : input
        if let slot = key.deleteLearningSlot, !isPredicting {
            guard let index = candidateIndex(forSlot: slot), let digit = Unicode.Scalar(49 + index) else {
                return .ignore
            }
            return .session(Key(character: digit, modifiers: key.modifiers), subpage: subpage)
        }
        guard key.modifiers.intersection([.control, .option, .command]).isEmpty else {
            return .session(key, subpage: subpage)
        }
        switch key.kind {
        case .right, .pageDown:
            guard !key.modifiers.contains(.shift) else { return .session(key, subpage: subpage) }
            if subpage + 1 < subpageCount { return .showSubpage(subpage + 1) }
            return .session(key, subpage: page.hasNext ? 0 : subpage)
        case .left, .pageUp:
            guard !key.modifiers.contains(.shift) else { return .session(key, subpage: subpage) }
            if subpage > 0 { return .showSubpage(subpage - 1) }
            return .session(key, subpage: page.hasPrevious ? .max : 0)
        case .character:
            // Address composition has only one verbatim candidate, so its
            // digits always reach the session unchanged.
            if subpageCount > 1, let scalar = key.scalar, scalar == " " || (49...57).contains(scalar.value) {
                let slot = scalar == " " ? 0 : Int(scalar.value - 49)
                // An unnumbered slot is a no-op, just like an out-of-range
                // digit in the shared session.
                guard let index = candidateIndex(forSlot: slot) else { return .session(Key(.up), subpage: subpage) }
                if subpage > 0, let digit = Unicode.Scalar(49 + index) {
                    return .session(Key(character: digit, modifiers: key.modifiers), subpage: 0)
                }
            }
        case .up, .down:
            return .session(key, subpage: subpage)
        default:
            break
        }
        return .session(key, subpage: 0)
    }
}

enum CandidateRenderer {
    private struct Text {
        let line: CTLine
        let leftOverhang: CGFloat
        let width: CGFloat

        init(_ line: CTLine) {
            self.line = line
            let bounds = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
            leftOverhang = bounds.isNull ? 0 : max(0, -bounds.minX)
            width = leftOverhang + max(CandidateRenderer.width(line), bounds.isNull ? 0 : bounds.maxX)
        }
    }

    private struct Note {
        let line: CTLine
        let font: CTFont
        let width: CGFloat

        init(_ text: String, font: CTFont) {
            self.font = font
            line = CandidateRenderer.line(text, font: font)
            width = CandidateRenderer.width(line)
        }
    }

    private struct Spacing {
        let cellInset: CGFloat
        let numberGap: CGFloat
        let cellGap: CGFloat

        func cellWidth(_ numberWidth: CGFloat) -> CGFloat {
            numberWidth + numberGap + 2 * cellInset
        }

        func rowPadding(count: Int, numberWidth: CGFloat) -> CGFloat {
            CGFloat(count) * cellWidth(numberWidth) + CGFloat(max(0, count - 1)) * cellGap
        }
    }

    /// M18b (same as Windows T55b): notes are about 0.6 times the candidate
    /// size, 11 pt at the medium size, and never smaller than this.
    static let minimumNoteSize: CGFloat = 10

    static func noteSize(_ size: CandidateSize) -> CGFloat {
        max(minimumNoteSize, 11 * size.pointSize / 18)
    }

    /// `notesPossible` is true when the settings can produce notes at all
    /// (Japanese or shape codes on); composition then keeps two lines from
    /// the first key so the window height never changes while typing.
    static func layout(_ composition: Composition, size: CandidateSize, maxWidth: CGFloat,
                       retainedWidth: CGFloat = 0, notesPossible: Bool = false, subpage requested: Int = 0,
                       incognito: Bool = false, memoryWarning: Bool = false) -> CandidateLayout {
        let scale = size.pointSize / 18
        let inset = min(10 * scale, maxWidth / 18)
        let normal = Spacing(cellInset: 7 * scale, numberGap: 5 * scale, cellGap: 4 * scale)
        let compact = Spacing(cellInset: 3 * scale, numberGap: 2 * scale, cellGap: scale)
        let smallSize = 13 * scale
        let small = font(.other, smallSize)
        let numberWidth = (1...9).map { width(line(String($0), font: small)) }.max() ?? 0
        let main = composition.candidates.map { Text(line($0.text, font: font($0.language, size.pointSize))) }
        let noteSize = noteSize(size)
        let notes = composition.candidates.map { candidate -> Note? in
            candidate.note.isEmpty ? nil : Note(candidate.note, font: font(candidate.language, noteSize))
        }
        // M18 / M18b (same as Windows T55 / T55b): notes go on a second line in
        // small gray type under their candidates. While notes are possible a
        // composition always has two lines, empty when the page has no notes,
        // so the height stays put. Predictions, and a page that has notes
        // anyway, get two lines only when the page has notes.
        let twoLines = (notesPossible && !composition.isPredicting) || notes.contains { $0 != nil }
        let bodies = zip(main, notes).map { text, note in max(text.width, twoLines ? note?.width ?? 0 : 0) }
        let maximum = maxWidth - 2 * inset

        // Composition may span several display pages. Predictions keep their
        // original digits on one page because navigation keys go to the host.
        var ranges: [Range<Int>] = []
        var start = 0
        var occupied: CGFloat = 0
        if !composition.isPredicting {
            for (index, body) in bodies.enumerated() {
                let cell = body + compact.cellWidth(numberWidth)
                if index > start && occupied + compact.cellGap + cell > maximum {
                    ranges.append(start..<index)
                    start = index
                    occupied = 0
                }
                occupied += (index == start ? 0 : compact.cellGap) + cell
            }
        }
        ranges.append(start..<main.count)
        let subpage = min(requested, ranges.count - 1)
        let range = ranges[subpage]
        let readingFont = font(.chinese, smallSize)
        let headerText = if composition.isCompositionFull {
            "已到长度上限，请先选字"
        } else {
            composition.isPredicting ? "联想" : composition.displayReading
        }
        let header = width(line(headerText, font: readingFont))
            + width(line(composition.forcedLanguage.forcedTitle, font: readingFont))
            + (incognito ? width(line(ModeHint.incognito.rawValue, font: readingFont)) + 8 * scale : 0)
            + (memoryWarning ? width(line("未保存", font: readingFont)) + 8 * scale : 0)
            + (composition.page.label != nil || ranges.count > 1 ? 68 * scale : 0) + 30 * scale
        let minimum = 9 * (2 * size.pointSize + 2 * normal.cellInset + 12 * scale) + 8 * normal.cellGap
        let resting = min(maximum, max(minimum, header))
        let fullBodyWidth = bodies[range].reduce(0, +)
        let fullRowWidth = fullBodyWidth + compact.rowPadding(count: range.count, numberWidth: numberWidth)
        let rowScale = composition.isPredicting && fullRowWidth > maximum ? maximum / fullRowWidth : 1
        let normalWidth = (fullBodyWidth + normal.rowPadding(count: range.count, numberWidth: numberWidth)) * rowScale
        let compactWidth = fullRowWidth * rowScale
        let requestedWidth = compactWidth > resting ? normalWidth : resting
        let needed = ceil(requestedWidth + 2 * inset)
        // Display subpages of one page keep the first subpage's width. Otherwise
        // the width follows M17: widen at once, shrink only when clearly narrower.
        let windowWidth = min(maxWidth, subpage > 0 ? max(needed, retainedWidth)
            : CandidateWidth.resolve(needed: needed, current: retainedWidth))
        let usable = windowWidth - 2 * inset
        let spacing = normalWidth <= usable ? normal : compact
        // One line: the candidate's 18-pt em box with 8 pt above and below.
        // Two lines add a 1.5-pt gap and the note's em box, with the same
        // padding, so the candidate stays where it is in a one-line cell.
        // (PingFang's ascent plus descent is 1.4 em, mostly internal leading;
        // its glyphs fill about 0.93 em, so the em box is the line height.)
        let padding = 8 * scale
        let noteGap = 1.5 * scale
        let cellHeight = 34 * scale + (twoLines ? noteGap + noteSize : 0)
        var x = inset
        let cells = range.map { index in
            let text = main[index]
            let fixed = spacing.cellWidth(numberWidth) * rowScale
            // Keep the full candidate visible even if the unscaled text exceeds the available width.
            let body = min(bodies[index] * rowScale, max(0, usable - fixed))
            let textWidth = min(text.width * rowScale, body)
            let textScale = text.width > 0 ? textWidth / text.width : 1
            let note = twoLines ? notes[index].flatMap { note in
                fittedLine(note.line, limit: body, font: note.font, truncation: .end)
            } : nil
            let frame = CGRect(x: x, y: 8 * scale, width: fixed + body, height: cellHeight)
            let textStart = x + (spacing.cellInset + numberWidth + spacing.numberGap) * rowScale
            x = frame.maxX + spacing.cellGap * rowScale
            return CandidateLayout.Cell(
                frame: frame, text: text.line, textX: textStart + text.leftOverhang * textScale,
                textScale: textScale, noteX: textStart, visibleNote: note
            )
        }
        return CandidateLayout(
            size: CGSize(width: windowWidth, height: ceil(cellHeight + 31 * scale)), cells: cells, range: range,
            subpage: subpage, subpageCount: ranges.count, page: composition.page, scale: scale,
            numberScale: rowScale, inset: inset, cellInset: spacing.cellInset * rowScale,
            headerCenter: cellHeight + 17 * scale, twoLines: twoLines, noteCenter: padding + noteSize / 2,
            isComposing: composition.isActive && !composition.isPredicting,
            isPredicting: composition.isPredicting, isCompositionFull: composition.isCompositionFull,
            headerText: headerText, incognito: incognito, memoryWarning: memoryWarning
        )
    }

    static func draw(_ composition: Composition, layout: CandidateLayout, width: CGFloat,
                     palette: CandidatePalette, hover: Int?, in context: CGContext) {
        let s = layout.scale
        drawBackground(CGSize(width: width, height: layout.size.height), scale: s, palette: palette, in: context)

        let small = font(.other, 13 * s)
        let smallChinese = font(.chinese, 13 * s)
        let forced = composition.forcedLanguage.forcedTitle
        var left = layout.inset
        for (label, color, visible) in [("未保存", palette.warning, layout.memoryWarning),
                                        (ModeHint.incognito.rawValue, palette.muted, layout.incognito)] where visible {
            let marker = line(label, font: smallChinese, color: color)
            let markerWidth = Self.width(marker)
            draw(marker, x: left, center: layout.headerCenter, limit: width - layout.inset - left,
                 font: smallChinese, color: color, in: context)
            left += markerWidth + 8 * s
        }
        var right = width - layout.inset
        if let page = layout.pageLabel {
            for (value, color) in [
                ("›", layout.hasNext ? palette.muted : palette.disabled),
                (page, palette.muted),
                ("‹", layout.hasPrevious ? palette.muted : palette.disabled),
            ] {
                let part = line(value, font: small, color: color)
                let partWidth = Self.width(part)
                right -= partWidth
                if right >= left {
                    draw(part, x: right, center: layout.headerCenter, limit: partWidth + 1, font: small, color: color, in: context)
                }
                right -= 5 * s
            }
        }
        if !forced.isEmpty {
            let status = line(forced, font: smallChinese, color: palette.muted)
            let statusWidth = Self.width(status)
            right -= statusWidth
            if right >= left {
                draw(status, x: right, center: layout.headerCenter, limit: statusWidth + 1, font: smallChinese, color: palette.muted, in: context)
            }
            right -= 12 * s
        }
        if let header = visibleHeader(layout, limit: right - left - 4 * s, palette: palette) {
            drawLine(header, x: left, center: layout.headerCenter, in: context)
        }

        for (index, cell) in layout.cells.enumerated() {
            let frame = cell.frame
            let primary = index == 0 && !composition.isPredicting
            if primary || hover == index {
                let rounded = continuousRoundedRect(frame, radius: cellCornerRadius * s)
                context.addPath(rounded)
                context.setFillColor(primary ? palette.accent.copy(alpha: palette.dark ? 0.25 : 0.14) ?? palette.hover : palette.hover)
                context.fillPath()
                if primary {
                    context.addPath(rounded)
                    context.setStrokeColor(palette.accent.copy(alpha: 0.58) ?? palette.accent)
                    context.setLineWidth(1)
                    context.strokePath()
                }
            }
            // With two lines the candidate keeps its place 17 pt below the
            // cell's top and the note sits under it; the highlight covers both.
            let center = layout.twoLines ? frame.maxY - 17 * s : frame.midY
            let number = line(String(index + 1), font: small, color: palette.muted)
            drawLine(number, x: frame.minX + layout.cellInset, center: center, scaleX: layout.numberScale, in: context)
            context.setFillColor(palette.text)
            drawLine(cell.text, x: cell.textX, center: center, scaleX: cell.textScale, in: context)

            if let note = cell.visibleNote {
                context.saveGState()
                context.clip(to: frame)
                context.setFillColor(palette.muted)
                drawLine(note, x: cell.noteX, center: frame.minY + layout.noteCenter, in: context)
                context.restoreGState()
            }
        }
    }

    static func visibleHeader(_ layout: CandidateLayout, limit: CGFloat, palette: CandidatePalette) -> CTLine? {
        let font = font(.chinese, 13 * layout.scale)
        let color = layout.isCompositionFull ? palette.warning : palette.muted
        let line = line(layout.headerText, font: font, color: color)
        return fittedLine(line, limit: limit, font: font, color: color,
                          truncation: layout.isCompositionFull || layout.isPredicting ? .end : .start)
    }

    static func modeHintSize(_ mode: ModeHint, size: CandidateSize) -> CGSize {
        // Measured, not counted: the guide hint mixes Latin letters with CJK.
        let text = width(line(mode.rawValue, font: font(.chinese, size.pointSize)))
        return CGSize(width: ceil(text + 1.4 * size.pointSize), height: ceil(2.0 * size.pointSize))
    }

    static func drawModeHint(_ mode: ModeHint, size: CandidateSize, palette: CandidatePalette, in context: CGContext) {
        let bounds = modeHintSize(mode, size: size)
        drawBackground(bounds, scale: size.pointSize / 18, palette: palette, in: context)
        let label = line(mode.rawValue, font: font(.chinese, size.pointSize), color: mode == .unsaved ? palette.warning : palette.text)
        drawLine(label, x: (bounds.width - width(label)) / 2, center: bounds.height / 2, in: context)
    }

    // Apple-style continuous corners. The highlight sits 8 pt above the
    // panel's bottom edge, so its radius is the panel's minus that gap and
    // the two curves stay concentric.
    static let panelCornerRadius: CGFloat = 16
    static let cellCornerRadius: CGFloat = 8

    /// A rounded rectangle with Apple's continuous ("squircle") corners, the
    /// curve `CALayer.cornerCurve = .continuous` draws: the edge eases into
    /// the corner instead of meeting a circular arc abruptly. Each corner
    /// starts 1.528 radii from the vertex; cubic Bézier approximation.
    static func continuousRoundedRect(_ rect: CGRect, radius: CGFloat) -> CGPath {
        let extent: CGFloat = 1.52866483
        let r = max(0, min(radius, min(rect.width, rect.height) / (2 * extent)))
        let path = CGMutablePath()
        guard r > 0 else {
            path.addRect(rect)
            return path
        }
        // Corner points in units of r: u runs back along the edge that comes
        // in, v along the edge that goes out. Symmetric about u = v.
        func corner(_ vertex: CGPoint, back a: CGVector, out b: CGVector) {
            func point(_ u: CGFloat, _ v: CGFloat) -> CGPoint {
                CGPoint(x: vertex.x + (a.dx * u + b.dx * v) * r, y: vertex.y + (a.dy * u + b.dy * v) * r)
            }
            path.addLine(to: point(extent, 0))
            path.addCurve(to: point(0.66993427, 0.06549600), control1: point(1.08849323, 0), control2: point(0.86840689, 0))
            path.addLine(to: point(0.63149399, 0.07491100))
            path.addCurve(to: point(0.07491100, 0.63149399), control1: point(0.37282392, 0.16905899),
                          control2: point(0.16905899, 0.37282392))
            path.addLine(to: point(0.06549600, 0.66993427))
            path.addCurve(to: point(0, extent), control1: point(0, 0.86840689), control2: point(0, 1.08849323))
        }
        path.move(to: CGPoint(x: rect.minX + extent * r, y: rect.minY))
        corner(CGPoint(x: rect.maxX, y: rect.minY), back: CGVector(dx: -1, dy: 0), out: CGVector(dx: 0, dy: 1))
        corner(CGPoint(x: rect.maxX, y: rect.maxY), back: CGVector(dx: 0, dy: -1), out: CGVector(dx: -1, dy: 0))
        corner(CGPoint(x: rect.minX, y: rect.maxY), back: CGVector(dx: 1, dy: 0), out: CGVector(dx: 0, dy: -1))
        corner(CGPoint(x: rect.minX, y: rect.minY), back: CGVector(dx: 0, dy: 1), out: CGVector(dx: 1, dy: 0))
        path.closeSubpath()
        return path
    }

    private static func drawBackground(_ size: CGSize, scale: CGFloat, palette: CandidatePalette, in context: CGContext) {
        let bounds = CGRect(x: 0.5, y: 0.5, width: size.width - 1, height: size.height - 1)
        let border = continuousRoundedRect(bounds, radius: panelCornerRadius * scale)
        context.addPath(border)
        context.setFillColor(palette.background)
        context.setStrokeColor(palette.border)
        context.setLineWidth(1)
        context.drawPath(using: .fillStroke)
    }

    private static func font(_ language: Language, _ size: CGFloat) -> CTFont {
        switch language {
        case .chinese: return CTFontCreateWithName("PingFangSC-Regular" as CFString, size, nil)
        case .japanese: return CTFontCreateWithName("HiraginoSans-W3" as CFString, size, nil)
        default: return CTFontCreateUIFontForLanguage(.system, size, nil)
            ?? CTFontCreateWithName("Helvetica" as CFString, size, nil)
        }
    }

    private static func line(_ text: String, font: CTFont, color: CGColor? = nil) -> CTLine {
        var attributes: [NSAttributedString.Key: Any] = [NSAttributedString.Key(kCTFontAttributeName as String): font]
        if let color {
            attributes[NSAttributedString.Key(kCTForegroundColorAttributeName as String)] = color
        } else {
            attributes[NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String)] = true
        }
        return CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attributes))
    }

    private static func width(_ line: CTLine) -> CGFloat {
        CTLineGetTypographicBounds(line, nil, nil, nil)
    }

    private static func draw(_ line: CTLine, x: CGFloat, center: CGFloat, limit: CGFloat,
                             font: CTFont, color: CGColor, in context: CGContext) {
        guard let visible = fittedLine(line, limit: limit, font: font, color: color, truncation: .end) else { return }
        drawLine(visible, x: x, center: center, in: context)
    }

    private static func fittedLine(_ line: CTLine, limit: CGFloat, font: CTFont, color: CGColor? = nil,
                                   truncation: CTLineTruncationType) -> CTLine? {
        guard limit > 0 else { return nil }
        guard width(line) > limit else { return line }
        let ellipsis = Self.line("…", font: font, color: color)
        return CTLineCreateTruncatedLine(line, limit, truncation, ellipsis)
    }

    private static func drawLine(_ line: CTLine, x: CGFloat, center: CGFloat, scaleX: CGFloat = 1,
                                 in context: CGContext) {
        var ascent: CGFloat = 0
        var descent: CGFloat = 0
        CTLineGetTypographicBounds(line, &ascent, &descent, nil)
        context.saveGState()
        context.translateBy(x: x, y: center - (ascent - descent) / 2)
        context.scaleBy(x: scaleX, y: 1)
        context.textMatrix = .identity
        context.textPosition = .zero
        CTLineDraw(line, context)
        context.restoreGState()
    }
}
