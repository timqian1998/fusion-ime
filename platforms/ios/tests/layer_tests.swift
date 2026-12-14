import CoreGraphics
import FusionKit
import QuartzCore
import XCTest
@testable import KeyboardKit

final class LayerTests: XCTestCase {
    private let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
    private let scale: CGFloat = 3

    private func makeLayers() throws -> KeyboardLayers {
        KeyboardLayers(viewport: try XCTUnwrap(KeyboardViewport(size: size, hostWidth: size.width,
                                                                 targetHeight: size.height, scale: scale)))
    }

    private func layout(_ state: KeyState = KeyState()) -> KeyboardLayout {
        KeyboardLayout(size: size, state: state, english: false, globe: true, returnTitle: "换行", comma: "，")
    }

    private func descendants(_ root: CALayer) -> [CALayer] {
        (root.sublayers ?? []).flatMap { [$0] + descendants($0) }
    }

    func testAppearanceChangesKeepKeyLayersAndRecolorThem() throws {
        let layers = try makeLayers()
        let light = KeyboardTheme(dark: false)
        let dark = KeyboardTheme(dark: true)
        let keys = layout()
        layers.updateKeys(keys, state: KeyState(), theme: light)
        layers.updateComma(keys, theme: light)
        let before = descendants(layers.keyArea)
        let fill = try XCTUnwrap(before.first { $0.backgroundColor == light.key })
        let glyph = try XCTUnwrap(before.first { $0.contents != nil })
        let originalInk = try XCTUnwrap(glyph.contents as AnyObject?)
        let frames = before.map(\.frame)

        layers.updateKeys(keys, state: KeyState(), theme: dark)
        layers.updateComma(keys, theme: dark)
        XCTAssertEqual(descendants(layers.keyArea).map(ObjectIdentifier.init), before.map(ObjectIdentifier.init))
        XCTAssertEqual(before.map(\.frame), frames)
        XCTAssertEqual(fill.backgroundColor, dark.key)
        XCTAssertNil(fill.contents)
        XCTAssertFalse(glyph.contents as AnyObject? === originalInk)
        XCTAssertNil(layers.root.backgroundColor)
    }

    func testCursorModeDimsOnlyGlyphsAndReusesEveryLayerAndBitmap() throws {
        let layers = try makeLayers()
        let keys = layout()
        let theme = KeyboardTheme(dark: false)
        layers.updateKeys(keys, state: KeyState(), theme: theme)
        layers.updateComma(keys, theme: theme)
        let before = KeyboardLayerUsage(root: layers.root)
        let baseLayers = descendants(layers.keyArea)
        let ink = baseLayers.filter { $0.contents != nil }
        let images = ink.compactMap { $0.contents as AnyObject? }.map(ObjectIdentifier.init)

        for active in [true, false] {
            layers.setCursorActive(active)
            XCTAssertEqual(descendants(layers.keyArea).map(ObjectIdentifier.init), baseLayers.map(ObjectIdentifier.init))
            XCTAssertEqual(ink.compactMap { $0.contents as AnyObject? }.map(ObjectIdentifier.init), images)
            XCTAssertTrue(ink.allSatisfy { $0.opacity == (active ? 0.30 : 1) })
            XCTAssertTrue(baseLayers.filter { $0.contents == nil }.allSatisfy { $0.opacity == 1 })
            let after = KeyboardLayerUsage(root: layers.root)
            XCTAssertEqual(after.pixels, before.pixels)
            XCTAssertEqual(after.layers, before.layers)
        }
    }

    func testCandidateHighlightUsesMeasuredColorsOnlyForActiveComposition() throws {
        let layers = try makeLayers()
        let items = [CandidateItem(text: "中国"), CandidateItem(text: "中")]
        let visible = BarLayout(width: size.width, hasCandidates: true, overlay: .keys).content
        for (dark, rgb) in [(false, [247, 248, 250]), (true, [54, 54, 57])] {
            let theme = KeyboardTheme(dark: dark)
            for active in [true, false] {
                let strip = CandidateLayout(items: items, width: visible.width, theme: theme, highlightFirst: active)
                layers.updateCandidates(strip, visible: CGRect(origin: .zero, size: visible.size),
                                        expanded: false, theme: theme)
                let fills = descendants(layers.strip.root).compactMap(\.backgroundColor)
                XCTAssertEqual(fills.count, active ? 1 : 0)
                if active {
                    let components = try XCTUnwrap(fills.first?.components)
                    XCTAssertEqual(components.prefix(3).map { Int(($0 * 255).rounded()) }, rgb)
                }
            }
        }
    }

    func testExpandedKeepsExistingKeyInkAndClearsPanelOnClose() throws {
        let layers = try makeLayers()
        let theme = KeyboardTheme(dark: false)
        let keys = layout()
        layers.updateKeys(keys, state: KeyState(), theme: theme)
        layers.updateComma(keys, theme: theme)
        let glyph = try XCTUnwrap(descendants(layers.keyArea).first { $0.contents != nil })
        let originalInk = try XCTUnwrap(glyph.contents as AnyObject?)
        let visible = CGRect(origin: .zero, size: keys.keyArea.size)
        let grid = CandidateLayout(items: [CandidateItem(text: "中国", note: "注释")],
                                   width: size.width, theme: theme, grid: true)
        layers.root.addSublayer(layers.panel.root)

        layers.setOverlay(.candidates)
        layers.updateCandidates(grid, visible: visible, expanded: true, theme: theme)
        layers.updateFilters(CandidatePanelLayout(area: keys.keyArea, selected: .auto, active: true,
                                                  japanese: true, english: true), theme: theme)
        XCTAssertTrue(layers.keyArea.isHidden)
        XCTAssertGreaterThan(KeyboardLayerUsage(root: layers.panel.root).pixels, 0)
        layers.setOverlay(.keys)
        XCTAssertFalse(layers.keyArea.isHidden)
        XCTAssertEqual(KeyboardLayerUsage(root: layers.panel.root).pixels, 0)
        XCTAssertTrue(glyph.contents as AnyObject? === originalInk)
    }

    func test123RetainsLettersAndTrimsNumericLayersOnReturn() throws {
        let layers = try makeLayers()
        let theme = KeyboardTheme(dark: false)
        var state = KeyState()
        layers.updateKeys(layout(state), state: state, theme: theme)
        let letters = try XCTUnwrap(layers.keyArea.sublayers?.first)
        let glyph = try XCTUnwrap(descendants(letters).first { $0.contents != nil })
        let originalInk = try XCTUnwrap(glyph.contents as AnyObject?)
        let initial = KeyboardLayerUsage(root: layers.root)

        for key in [KeyboardKey.numbers, .more, .alphabet] {
            _ = state.tap(key, at: 0)
            layers.updateKeys(layout(state), state: state, theme: theme)
            XCTAssertEqual(letters.isHidden, state.panel != .letters)
            XCTAssertTrue(glyph.contents as AnyObject? === originalInk)
        }
        XCTAssertEqual(KeyboardLayerUsage(root: layers.root).pixels, initial.pixels)
        XCTAssertEqual(KeyboardLayerUsage(root: layers.root).layers, initial.layers)
    }

    func testReleasingHiddenInkKeepsTheVisibleKeysAndRedrawsTheLettersOnReturn() throws {
        let layers = try makeLayers()
        let theme = KeyboardTheme(dark: false)
        var state = KeyState()
        layers.updateKeys(layout(state), state: state, theme: theme)
        let initial = KeyboardLayerUsage(root: layers.root)
        layers.releaseHidden(strip: .zero, panel: .zero)
        XCTAssertEqual(KeyboardLayerUsage(root: layers.root).pixels, initial.pixels, "visible letters stay")

        let letters = try XCTUnwrap(layers.keyArea.sublayers?.first)
        let symbols = try XCTUnwrap(layers.keyArea.sublayers?[1])
        _ = state.tap(.numbers, at: 0)
        layers.updateKeys(layout(state), state: state, theme: theme)
        let shown = KeyboardLayerUsage(root: symbols).pixels
        XCTAssertGreaterThan(KeyboardLayerUsage(root: letters).pixels, 0)
        layers.releaseHidden(strip: .zero, panel: .zero)
        XCTAssertEqual(KeyboardLayerUsage(root: letters).pixels, 0)
        XCTAssertEqual(KeyboardLayerUsage(root: symbols).pixels, shown)

        _ = state.tap(.alphabet, at: 1)
        layers.updateKeys(layout(state), state: state, theme: theme)
        XCTAssertEqual(KeyboardLayerUsage(root: layers.root).pixels, initial.pixels)
        XCTAssertEqual(KeyboardLayerUsage(root: layers.root).layers, initial.layers)
    }

    func testReleasingFontsKeepsLaidOutTextAndDrawsTheSameAgain() throws {
        let theme = KeyboardTheme(dark: false)
        let items = [CandidateItem(text: "寿司"), CandidateItem(text: "すし", note: "寿司", japanese: true),
                     CandidateItem(text: "sushi")]
        func image(_ layout: CandidateLayout) throws -> [UInt8] {
            let drawing = KeyboardDrawing(theme: theme)
            return try render { context in
                drawing.candidates(layout, hairline: 1 / scale).flatMap { $0.elements() }.forEach { $0.draw(in: context) }
            }
        }
        let before = CandidateLayout(items: items, width: size.width, theme: theme, grid: true)
        let expected = try image(before)
        XCTAssertGreaterThan(Set(expected).count, 2)
        CandidateLayout.releaseCaches()
        XCTAssertEqual(try image(before), expected)
        let after = CandidateLayout(items: items, width: size.width, theme: theme, grid: true)
        XCTAssertEqual(after.cells.map(\.frame), before.cells.map(\.frame))
        XCTAssertEqual(try image(after), expected)
    }

    func testReleasingHiddenInkKeepsThePanelPageAndTheKeysBehindIt() throws {
        let layers = try makeLayers()
        let theme = KeyboardTheme(dark: false)
        layers.updateKeys(layout(), state: KeyState(), theme: theme)
        let keys = KeyboardLayerUsage(root: layers.keyArea).pixels
        let items = (0..<64).map { CandidateItem(text: "词条\($0)") }
        let grid = CandidateLayout(items: items, width: 180, theme: theme, grid: true)
        let visible = CGRect(x: 0, y: 90, width: 180, height: 102)
        layers.setOverlay(.candidates)
        layers.updateCandidates(grid, visible: visible, expanded: true, theme: theme)
        let frames = KeyboardDrawing(theme: theme).candidates(grid, hairline: 1 / scale).map(\.frame)
        let onScreen = Set(frames.indices.filter { frames[$0].intersects(visible) })
        XCTAssertTrue(layers.panel.realizedIndices.isStrictSuperset(of: onScreen))

        layers.releaseHidden(strip: .zero, panel: visible)
        XCTAssertEqual(layers.panel.realizedIndices, onScreen)
        XCTAssertEqual(KeyboardLayerUsage(root: layers.keyArea).pixels, keys)
        layers.panel.updateVisible(visible.offsetBy(dx: 0, dy: 1))
        XCTAssertTrue(layers.panel.realizedIndices.isStrictSuperset(of: onScreen), "scrolling prefetches again")
    }

    func testScrollingRealizesOnlyTheVisiblePageAndOnePageOfPrefetch() throws {
        let theme = KeyboardTheme(dark: false)
        let items = (0..<64).map { CandidateItem(text: "词条\($0)") }
        let layers = try makeLayers()
        for grid in [true, false] {
            let candidates = CandidateLayout(items: items, width: 180, theme: theme, grid: grid)
            let firstPage = CGRect(x: 0, y: 0, width: 180, height: grid ? 102 : 40)
            let scroll = grid ? layers.panel : layers.strip
            layers.updateCandidates(candidates, visible: firstPage, expanded: grid, theme: theme)
            let first = scroll.realizedIndices
            XCTAssertFalse(first.isEmpty)
            XCTAssertTrue(first.contains(0))
            let frames = KeyboardDrawing(theme: theme).candidates(candidates, hairline: 1 / scale).map(\.frame)
            XCTAssertLessThan(first.count, frames.count)
            let prefetch = firstPage.insetBy(dx: grid ? 0 : -90, dy: grid ? -51 : 0)
            XCTAssertEqual(first, Set(frames.indices.filter { frames[$0].intersects(prefetch) }))
            let oldGlyphs = descendants(scroll.root).filter { $0.contents != nil }
            scroll.updateVisible(firstPage.offsetBy(dx: grid ? 0 : 1, dy: grid ? 1 : 0))
            XCTAssertEqual(descendants(scroll.root).filter { $0.contents != nil }.map(ObjectIdentifier.init),
                           oldGlyphs.map(ObjectIdentifier.init))

            let lastPage = firstPage.offsetBy(dx: grid ? 0 : candidates.size.width - firstPage.width,
                                             dy: grid ? candidates.size.height - firstPage.height : 0)
            scroll.updateVisible(lastPage)
            XCTAssertTrue(first.isDisjoint(with: scroll.realizedIndices))
            XCTAssertTrue(oldGlyphs.allSatisfy { $0.contents == nil })
            XCTAssertTrue(scroll.realizedIndices.contains(frames.count - 1))
        }
    }

    func testTypingRasterizesOnlyVisibleCandidatesUntilUserScrolls() throws {
        let theme = KeyboardTheme(dark: false)
        let layers = try makeLayers()
        let candidates = CandidateLayout(items: (0..<24).map { CandidateItem(text: "候选项\($0)") },
                                         width: 180, theme: theme)
        let visible = CGRect(x: 0, y: 0, width: 180, height: 40)
        let artwork = KeyboardDrawing(theme: theme).candidates(candidates, hairline: 1 / scale)
        layers.updateCandidates(candidates, visible: visible, expanded: false, theme: theme, prefetch: false)
        XCTAssertEqual(layers.strip.realizedIndices, Set(artwork.indices.filter { artwork[$0].frame.intersects(visible) }))
        let scrolled = visible.offsetBy(dx: 10, dy: 0)
        layers.strip.updateVisible(scrolled)
        let prefetch = scrolled.insetBy(dx: -90, dy: 0)
        XCTAssertEqual(layers.strip.realizedIndices, Set(artwork.indices.filter { artwork[$0].frame.intersects(prefetch) }))
    }

    func testUsageIncludesHiddenKeysScrollContentAndPopupsAndClearDropsAllInk() throws {
        let layers = try makeLayers()
        let theme = KeyboardTheme(dark: false)
        let keys = layout()
        let viewport = CGRect(origin: .zero, size: keys.keyArea.size)
        let stripBounds = CGRect(x: 0, y: 0, width: 180, height: 28)
        layers.root.addSublayer(layers.panel.root)
        layers.root.addSublayer(layers.strip.root)
        layers.root.addSublayer(layers.popupRoot)
        layers.updateKeys(keys, state: KeyState(), theme: theme)
        layers.updateComma(keys, theme: theme)
        let baseline = KeyboardLayerUsage(root: layers.root)
        var previous = baseline
        let items = [CandidateItem(text: "日本語", note: "にほんご", japanese: true)]
        layers.updateCandidates(CandidateLayout(items: items, width: 180, theme: theme), visible: stripBounds,
                                expanded: false, theme: theme)
        let strip = KeyboardLayerUsage(root: layers.strip.root)
        var usage = KeyboardLayerUsage(root: layers.root)
        XCTAssertGreaterThan(strip.pixels, 0)
        XCTAssertEqual(usage.pixels, previous.pixels + strip.pixels)

        previous = usage
        layers.setOverlay(.candidates)
        layers.updateCandidates(CandidateLayout(items: items, width: size.width, theme: theme, grid: true),
                                visible: viewport, expanded: true, theme: theme)
        let panel = KeyboardLayerUsage(root: layers.panel.root)
        usage = KeyboardLayerUsage(root: layers.root)
        XCTAssertGreaterThan(panel.pixels, 0)
        XCTAssertEqual(usage.pixels, previous.pixels + panel.pixels)
        XCTAssertGreaterThan(usage.layers, previous.layers)

        previous = usage
        let q = try XCTUnwrap(keys.keys.first { $0.key == .letter("q") })
        layers.updatePopup(pressed: q, layout: keys, choices: [], selected: nil, theme: theme)
        let popup = KeyboardLayerUsage(root: layers.popupRoot)
        usage = KeyboardLayerUsage(root: layers.root)
        XCTAssertGreaterThan(popup.pixels, 0)
        XCTAssertEqual(usage.pixels, previous.pixels + popup.pixels)
        XCTAssertLessThan(baseline.pixels + strip.pixels + max(panel.pixels, popup.pixels), 100_000)
        print("Layer pixels @3x: keys=\(baseline.pixels) strip=\(strip.pixels) panel=\(panel.pixels) popup=\(popup.pixels)")

        let oldLayers = descendants(layers.root)
        layers.clear()
        XCTAssertTrue(oldLayers.allSatisfy { $0.contents == nil })
        XCTAssertEqual(KeyboardLayerUsage(root: layers.root).pixels, 0)
    }

    func testLayerSnapshotMatchesDirectArtworkDrawing() throws {
        for dark in [false, true] {
            let theme = KeyboardTheme(dark: dark)
            let keys = layout()
            let layers = try makeLayers()
            let key = try XCTUnwrap(keys.keys.first { $0.key == .letter("q") })
            let comma = try XCTUnwrap(keys.keys.first { $0.key == .comma })
            let choices = keys.punctuationChoices(for: comma, english: false)
            let selected = choices.first?.key
            layers.updateKeys(keys, state: KeyState(), theme: theme)
            layers.updateComma(keys, theme: theme)
            layers.root.addSublayer(layers.popupRoot)
            let drawing = KeyboardDrawing(theme: theme)

            for showsPunctuation in [false, true] {
                layers.updatePopup(pressed: key, layout: keys, choices: showsPunctuation ? choices : [],
                                   selected: selected, theme: theme)
                let direct = try render { context in
                    for frame in keys.keys { drawing.key(frame, shift: .lower).forEach { $0.draw(in: context) } }
                    let popup = showsPunctuation ? drawing.punctuation(choices, selected: selected)
                        : drawing.bubble(key, layout: keys, shift: .lower)
                    popup.forEach { $0.draw(in: context) }
                }
                let composited = try render { KeyboardDiagnostics.renderLayers(layers.root, in: $0) }
                let largeDeltas = zip(direct, composited).filter { abs(Int($0) - Int($1)) > 24 }.count
                XCTAssertLessThan(Double(largeDeltas) / Double(direct.count), 0.002)
            }
        }
    }

    private func render(_ draw: (CGContext) -> Void) throws -> [UInt8] {
        let context = try XCTUnwrap(CGContext(data: nil, width: Int(size.width * scale), height: Int(size.height * scale),
                                              bitsPerComponent: 8, bytesPerRow: 0,
                                              space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                              bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue))
        context.translateBy(x: 0, y: size.height * scale)
        context.scaleBy(x: scale, y: -scale)
        draw(context)
        let data = try XCTUnwrap(context.data)
        return Array(UnsafeBufferPointer(start: data.assumingMemoryBound(to: UInt8.self),
                                         count: context.height * context.bytesPerRow))
    }
}
