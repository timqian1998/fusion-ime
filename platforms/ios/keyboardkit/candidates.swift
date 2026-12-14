import CoreGraphics
import CoreText
import Foundation
import FusionKit

public struct CandidateItem: Equatable {
    public let text: String
    public let note: String
    public let japanese: Bool

    public init(_ candidate: Candidate) {
        self.init(text: candidate.text, note: candidate.note, japanese: candidate.language == .japanese)
    }

    public init(text: String, note: String = "", japanese: Bool = false) {
        self.text = text
        self.note = note
        self.japanese = japanese
    }
}

struct TextLayout {
    private static let fonts: NSCache<NSString, CTFont> = {
        let cache = NSCache<NSString, CTFont>()
        cache.countLimit = 24
        return cache
    }()
    private static let coverage: NSCache<NSString, NSNumber> = {
        let cache = NSCache<NSString, NSNumber>()
        cache.countLimit = 4096
        return cache
    }()

    /// The next text loads its font again. Fonts hold their shaping tables until then.
    static func releaseCaches() {
        fonts.removeAllObjects()
        coverage.removeAllObjects()
    }

    let lines: [CTLine]
    let widths: [CGFloat]
    let lineHeight: CGFloat

    var width: CGFloat { widths.max() ?? 0 }
    var height: CGFloat { CGFloat(lines.count) * lineHeight }

    init(_ text: String, size: CGFloat, color: CGColor, weight: Bool = false, japanese: Bool = false,
         maxWidth: CGFloat? = nil) {
        lineHeight = ceil(size * 1.28)
        guard !text.isEmpty else {
            lines = []
            widths = []
            return
        }
        let paragraph = Self.attributed(text, size: size, color: color, weight: weight, japanese: japanese)
        if let maxWidth {
            let setter = CTTypesetterCreateWithAttributedString(paragraph)
            var start = 0
            var lines: [CTLine] = []
            while start < paragraph.length {
                let count = max(1, CTTypesetterSuggestLineBreak(setter, start, Double(maxWidth)))
                lines.append(CTTypesetterCreateLine(setter, CFRange(location: start, length: count)))
                start += count
            }
            self.lines = lines
        } else {
            lines = [CTLineCreateWithAttributedString(paragraph)]
        }
        widths = lines.map { ceil(CTLineGetTypographicBounds($0, nil, nil, nil)) }
    }

    /// Whether the candidate font or one of its system fallbacks has a glyph for every character.
    /// The dictionaries list every Unihan reading. Most CJK Extension B and later ideographs have
    /// no font on iOS or macOS, so CoreText falls back to LastResort, which draws a box.
    /// Measured on iOS 26 and macOS 26: every BMP character in the dictionaries (Extension A
    /// included) has a real font, so only text outside the BMP is checked, once per text.
    static func canDraw(_ text: String, japanese: Bool, checkBMP: Bool = false) -> Bool {
        guard checkBMP || text.unicodeScalars.contains(where: { $0.value > 0xFFFF }) else { return true }
        let key = "\(japanese ? "ja" : "zh")\t\(text)" as NSString
        if let known = coverage.object(forKey: key) { return known.boolValue }
        let line = CTLineCreateWithAttributedString(attributed(text, size: CandidateLayout.pointSize,
                                                               color: nil, weight: false, japanese: japanese))
        let runs = CTLineGetGlyphRuns(line) as? [CTRun] ?? []
        let drawable = runs.allSatisfy { run in
            let attributes = CTRunGetAttributes(run) as NSDictionary
            guard let value = attributes[kCTFontAttributeName as String],
                  CFGetTypeID(value as CFTypeRef) == CTFontGetTypeID() else { return true }
            let font = value as! CTFont
            guard CTFontCopyPostScriptName(font) as String != "LastResort" else { return false }
            let count = CTRunGetGlyphCount(run)
            var glyphs = [CGGlyph](repeating: 0, count: count)
            CTRunGetGlyphs(run, CFRange(location: 0, length: count), &glyphs)
            return !glyphs.contains(0)
        }
        coverage.setObject(NSNumber(value: drawable), forKey: key)
        return drawable
    }

    private static func attributed(_ text: String, size: CGFloat, color: CGColor?, weight: Bool,
                                   japanese: Bool) -> NSAttributedString {
        var attributes: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): font(size: size, weight: weight, japanese: japanese),
            NSAttributedString.Key(kCTLanguageAttributeName as String): japanese ? "ja" : "zh-Hans",
        ]
        if let color { attributes[NSAttributedString.Key(kCTForegroundColorAttributeName as String)] = color }
        return NSAttributedString(string: text, attributes: attributes)
    }

    private static func font(size: CGFloat, weight: Bool, japanese: Bool) -> CTFont {
        let style = japanese ? "ja" : (weight ? "emphasized" : "regular")
        let key = "\(style)-\(size)" as NSString
        if let font = fonts.object(forKey: key) { return font }
        let font: CTFont
        if japanese {
            font = CTFontCreateWithName("HiraginoSans-W4" as CFString, size, nil)
        } else {
            let type: CTFontUIFontType = weight ? .emphasizedSystem : .system
            font = CTFontCreateUIFontForLanguage(type, size, "zh-Hans" as CFString)
                ?? CTFontCreateWithName("Helvetica" as CFString, size, nil)
        }
        fonts.setObject(font, forKey: key)
        return font
    }

    private func baseline(at point: CGPoint, line index: Int, centeredIn width: CGFloat?) -> CGPoint {
        CGPoint(x: point.x + (width.map { ($0 - widths[index]) / 2 } ?? 0),
                y: point.y + (CGFloat(index) + 0.78) * lineHeight)
    }

    func inkBounds(at point: CGPoint, centeredIn width: CGFloat?) -> CGRect {
        var bounds = CGRect.null
        for (index, line) in lines.enumerated() {
            let origin = baseline(at: point, line: index, centeredIn: width)
            let ink = CTLineGetImageBounds(line, nil)
            guard !ink.isEmpty else { continue }
            bounds = bounds.union(CGRect(x: origin.x + ink.minX, y: origin.y - ink.maxY,
                                         width: ink.width, height: ink.height))
        }
        return bounds.insetBy(dx: -1, dy: -1)
    }

    func draw(in context: CGContext, at point: CGPoint, centeredIn width: CGFloat? = nil) {
        for (index, line) in lines.enumerated() {
            let origin = baseline(at: point, line: index, centeredIn: width)
            context.saveGState()
            context.translateBy(x: origin.x, y: origin.y)
            context.scaleBy(x: 1, y: -1)
            context.textMatrix = .identity
            context.textPosition = .zero
            CTLineDraw(line, context)
            context.restoreGState()
        }
    }
}

public struct CandidateCell {
    public let index: Int
    public let frame: CGRect
    public let textOrigin: CGPoint
    public let noteOrigin: CGPoint?
    let text: TextLayout
    let note: TextLayout
}

public struct CandidateLayout {
    public static let pointSize: CGFloat = 20

    /// Call when the keyboard hides or memory is short. Text that is still on screen keeps its own fonts.
    public static func releaseCaches() { TextLayout.releaseCaches() }

    public let cells: [CandidateCell]
    public let size: CGSize
    public let highlightFirst: Bool
    let rows: [Range<Int>]
    let grid: Bool

    public init(items: [CandidateItem], width: CGFloat, theme: KeyboardTheme,
                grid: Bool = false, highlightFirst: Bool = false, skip: Int = 0, headerNotes: Bool = false) {
        self.grid = grid
        self.highlightFirst = highlightFirst
        let horizontal: CGFloat = grid ? 9 : 10
        let maxWidth = max(1, width - 2 * horizontal)
        var x: CGFloat = 0
        var y: CGFloat = 0
        var cells: [CandidateCell] = []
        var rows: [Range<Int>] = []
        var row: [(index: Int, text: TextLayout, note: TextLayout, width: CGFloat)] = []

        func appendRow() {
            guard !row.isEmpty else { return }
            let hasNotes = row.contains { !$0.note.lines.isEmpty }
            let textHeight = row.map { $0.text.height }.max() ?? 0
            let noteHeight = hasNotes ? (row.map { $0.note.height }.max() ?? 0) + 1 : 0
            let height: CGFloat = grid ? max(45, textHeight + noteHeight + 12) : KeyboardLayout.barHeight - 8
            let rowStart = cells.count
            var left: CGFloat = 0
            for item in row {
                let frame = CGRect(x: left, y: y, width: item.width, height: height)
                let contentY = frame.midY - (textHeight + noteHeight) / 2
                let textOrigin = CGPoint(x: hasNotes ? frame.minX + horizontal : frame.midX - item.text.width / 2,
                                         y: contentY)
                let noteOrigin = item.note.lines.isEmpty ? nil
                    : CGPoint(x: textOrigin.x, y: contentY + item.text.height + 1)
                cells.append(CandidateCell(index: item.index, frame: frame, textOrigin: textOrigin,
                                           noteOrigin: noteOrigin, text: item.text, note: item.note))
                left += item.width + (grid ? 0 : 3)
            }
            rows.append(rowStart..<cells.count)
            y += height
            row.removeAll(keepingCapacity: true)
        }

        for (index, item) in items.enumerated().dropFirst(skip) {
            // Hide candidates that would draw as boxes. Cells keep their item index, so taps still
            // select the right candidate. Space commits the first candidate, so it always shows.
            guard index == 0 || TextLayout.canDraw(item.text, japanese: item.japanese) else { continue }
            let text = TextLayout(item.text, size: Self.pointSize,
                                  color: theme.text,
                                  japanese: item.japanese, maxWidth: grid ? maxWidth : nil)
            let note = TextLayout(grid || headerNotes ? item.note : "", size: grid ? 11 : 10, color: theme.note,
                                  maxWidth: grid ? maxWidth : nil)
            let cellWidth = max(grid ? min(53, width) : 40, max(text.width, note.width) + 2 * horizontal)
            if grid, x > 0, x + cellWidth > width {
                appendRow()
                x = 0
            }
            row.append((index, text, note, grid ? min(width, cellWidth) : cellWidth))
            x += cellWidth + (grid ? 0 : 3)
        }
        appendRow()
        self.cells = cells
        self.rows = rows
        size = CGSize(width: grid ? width : max(0, x - 3), height: grid ? y : KeyboardLayout.barHeight - 8)
    }

    public func fittingCount(in width: CGFloat) -> Int {
        guard !cells.isEmpty else { return 0 }
        return max(1, cells.prefix { $0.frame.maxX <= width }.count)
    }

    /// The `skip` for a grid that continues after this strip: the items up to the last cell that
    /// fits, counting hidden items, which have no cell.
    public func fittingItems(in width: CGFloat) -> Int {
        let count = fittingCount(in: width)
        return count == 0 ? 0 : cells[count - 1].index + 1
    }
}
