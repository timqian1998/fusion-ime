import CoreGraphics
import QuartzCore
import Foundation

private let artworkColorSpace = CGColorSpace(name: CGColorSpace.sRGB)!

private final class ArtworkLayers {
    let root = CALayer()
    private var layers: [CALayer] = []
    private let shapeLayers: Bool
    private var inkOpacity: Float = 1

    init(shapeLayers: Bool = false) { self.shapeLayers = shapeLayers }

    func update(_ artwork: [Artwork], scale: CGFloat, rasterClip: CGRect = .infinite) {
        trim(to: artwork.count)
        for (index, element) in artwork.enumerated() {
            let layer: CALayer
            if index < layers.count {
                layer = layers[index]
            } else {
                layer = shapeLayers ? CAShapeLayer() : CALayer()
                root.addSublayer(layer)
                layers.append(layer)
            }
            (layer as? CAShapeLayer)?.path = nil
            switch element {
            case let .fill(rect, color, radius):
                if inkOpacity != 1 { layer.opacity = 1 }
                layer.contents = nil
                layer.frame = rect.isEmpty ? .zero : rect
                layer.backgroundColor = color
                layer.cornerRadius = radius
            case let .shape(path, color):
                if inkOpacity != 1 { layer.opacity = 1 }
                layer.contents = nil
                layer.backgroundColor = nil
                layer.cornerRadius = 0
                layer.frame = path.boundingBoxOfPath
                var translation = CGAffineTransform(translationX: -layer.frame.minX, y: -layer.frame.minY)
                if let shape = layer as? CAShapeLayer {
                    shape.path = path.copy(using: &translation)
                    shape.fillColor = color
                }
            case let .ink(bounds, draw):
                if inkOpacity != 1 { layer.opacity = inkOpacity }
                layer.backgroundColor = nil
                layer.cornerRadius = 0
                // Align both edges in pixels to preserve the original fractional glyph origin.
                let bounds = bounds.intersection(rasterClip)
                guard !bounds.isEmpty else { layer.contents = nil; continue }
                let pixels = CGRect(x: bounds.minX * scale, y: bounds.minY * scale,
                                    width: bounds.width * scale, height: bounds.height * scale).integral
                let frame = CGRect(x: pixels.minX / scale, y: pixels.minY / scale,
                                   width: pixels.width / scale, height: pixels.height / scale)
                layer.frame = frame
                layer.contentsScale = scale
                layer.contents = Self.image(width: Int(pixels.width), height: Int(pixels.height),
                                            frame: frame, scale: scale, draw: draw)
            }
        }
    }

    func clear() { trim(to: 0) }

    func setInkOpacity(_ opacity: Float) {
        guard opacity != inkOpacity else { return }
        inkOpacity = opacity
        for layer in layers where layer.contents != nil { layer.opacity = opacity }
    }

    private func trim(to count: Int) {
        while layers.count > count {
            let layer = layers.removeLast()
            layer.contents = nil
            layer.removeFromSuperlayer()
        }
    }

    private static func image(width: Int, height: Int, frame: CGRect, scale: CGFloat,
                              draw: (CGContext) -> Void) -> CGImage? {
        guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                      bytesPerRow: 0, space: artworkColorSpace,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: scale, y: -scale)
        context.translateBy(x: -frame.minX, y: -frame.minY)
        draw(context)
        return context.makeImage()
    }
}

public final class KeyboardScrollLayers {
    public let root = CALayer()
    private let scale: CGFloat
    private let vertical: Bool
    private var items: [ScrollArtwork] = []
    private var realized: [Int: ArtworkLayers] = [:]
    private var rasterWindow = CGRect.null
    private var viewportSize = CGSize.zero
    private var prefetching = true

    init(scale: CGFloat, vertical: Bool) {
        self.scale = scale
        self.vertical = vertical
    }

    func setArtwork(_ items: [ScrollArtwork], visible: CGRect, prefetch: Bool) {
        self.items = items
        rasterWindow = .null
        updateVisible(visible, prefetch: prefetch)
    }

    public func updateVisible(_ visible: CGRect, prefetch: Bool = true) {
        guard !visible.isEmpty else { clearLayers(); rasterWindow = .null; return }
        // Keep one viewport of prefetch, split between the leading and trailing edges.
        // Recenter when a quarter page has scrolled so tiny offset changes reuse the same glyphs.
        guard prefetch != prefetching || viewportSize != visible.size
            || !rasterWindow.insetBy(dx: vertical ? 0 : visible.width / 4,
                                    dy: vertical ? visible.height / 4 : 0).contains(visible)
        else { return }
        viewportSize = visible.size
        prefetching = prefetch
        let oldWindow = rasterWindow
        rasterWindow = prefetch
            ? visible.insetBy(dx: vertical ? 0 : -visible.width / 2, dy: vertical ? -visible.height / 2 : 0)
            : visible
        let indices = items.indices.filter { items[$0].frame.intersects(rasterWindow) }
        let wanted = Set(indices)
        for index in realized.keys.filter({ !wanted.contains($0) }) {
            let group = realized.removeValue(forKey: index)
            group?.clear()
            group?.root.removeFromSuperlayer()
        }
        for index in indices {
            let item = items[index]
            if let group = realized[index] {
                // Only boundary items can have cropped glyphs to replace as the window moves.
                if !oldWindow.contains(item.frame) || !rasterWindow.contains(item.frame) {
                    group.update(item.elements(), scale: scale, rasterClip: rasterWindow)
                }
            } else {
                let group = ArtworkLayers()
                group.update(item.elements(), scale: scale, rasterClip: rasterWindow)
                root.addSublayer(group.root)
                realized[index] = group
            }
        }
    }

    public func clear() {
        clearLayers()
        items = []
        rasterWindow = .null
    }

    private func clearLayers() {
        for group in realized.values {
            group.clear()
            group.root.removeFromSuperlayer()
        }
        realized.removeAll()
    }

    var realizedIndices: Set<Int> { Set(realized.keys) }
}

public final class KeyboardLayers {
    public let root = CALayer()
    public let popupRoot: CALayer
    public let strip: KeyboardScrollLayers
    public let panel: KeyboardScrollLayers
    let keyArea = CALayer()
    private let letters = ArtworkLayers()
    private let symbols = ArtworkLayers()
    private let comma = ArtworkLayers()
    private let bar = ArtworkLayers()
    private let popup = ArtworkLayers(shapeLayers: true)
    private let filters = ArtworkLayers()
    private let scale: CGFloat

    private struct KeyStyle: Equatable {
        let keys: [KeyFrame]
        let shift: ShiftState
        let dark: Bool
    }

    private var letterStyle: KeyStyle?
    private var symbolStyle: KeyStyle?
    private var commaStyle: KeyStyle?

    public init(viewport: KeyboardViewport) {
        scale = viewport.scale
        strip = KeyboardScrollLayers(scale: scale, vertical: false)
        panel = KeyboardScrollLayers(scale: scale, vertical: true)
        popupRoot = popup.root
        root.frame = CGRect(origin: .zero, size: viewport.size)
        popupRoot.frame = root.bounds
        popupRoot.masksToBounds = true
        root.addSublayer(keyArea)
        root.addSublayer(bar.root)
        root.addSublayer(filters.root)
        keyArea.addSublayer(letters.root)
        keyArea.addSublayer(symbols.root)
        keyArea.addSublayer(comma.root)
    }

    public func setOverlay(_ overlay: KeyboardOverlay) {
        keyArea.isHidden = overlay != .keys
        if overlay == .keys {
            panel.clear()
            filters.clear()
        }
    }

    public func setCursorActive(_ active: Bool) {
        let opacity: Float = active ? 0.30 : 1
        letters.setInkOpacity(opacity)
        symbols.setInkOpacity(opacity)
        comma.setInkOpacity(opacity)
    }

    @discardableResult
    public func updateKeys(_ layout: KeyboardLayout, state: KeyState, theme: KeyboardTheme) -> Bool {
        let alphabet = state.panel == .letters
        let visibilityChanged = letters.root.isHidden == alphabet
        letters.root.isHidden = !alphabet
        symbols.root.isHidden = alphabet
        if alphabet, symbolStyle != nil {
            symbols.clear()
            symbolStyle = nil
        }
        let style = KeyStyle(keys: layout.keys.filter { $0.key != .comma }, shift: state.shift, dark: theme.dark)
        guard style != (alphabet ? letterStyle : symbolStyle) else { return visibilityChanged }
        let drawing = KeyboardDrawing(theme: theme)
        let artwork = style.keys.flatMap { drawing.key($0, shift: state.shift) }
        if alphabet {
            letters.update(artwork, scale: scale)
            letterStyle = style
        } else {
            symbols.update(artwork, scale: scale)
            symbolStyle = style
        }
        return true
    }

    @discardableResult
    public func updateComma(_ layout: KeyboardLayout, theme: KeyboardTheme) -> Bool {
        let style = KeyStyle(keys: layout.keys.filter { $0.key == .comma }, shift: .lower, dark: theme.dark)
        guard style != commaStyle else { return false }
        let drawing = KeyboardDrawing(theme: theme)
        comma.update(style.keys.flatMap { drawing.key($0, shift: .lower) }, scale: scale)
        commaStyle = style
        return true
    }

    public func updateBar(_ layout: BarLayout, expanded: Bool, warning: String?, theme: KeyboardTheme) {
        bar.update(KeyboardDrawing(theme: theme).bar(layout, expanded: expanded,
                                                     warning: warning, hairline: 1 / scale), scale: scale)
    }

    public func updateCandidates(_ layout: CandidateLayout, visible: CGRect, expanded: Bool, theme: KeyboardTheme,
                                 prefetch: Bool = true) {
        let scroller = expanded ? panel : strip
        scroller.setArtwork(KeyboardDrawing(theme: theme).candidates(layout, hairline: 1 / scale), visible: visible,
                             prefetch: prefetch)
    }

    public func updateFilters(_ layout: CandidatePanelLayout, theme: KeyboardTheme) {
        filters.update(KeyboardDrawing(theme: theme).filters(layout, hairline: 1 / scale), scale: scale)
    }

    public func updatePopup(pressed: KeyFrame?, layout: KeyboardLayout, choices: [KeyFrame],
                            selected: KeyboardKey?, shift: ShiftState = .lower, theme: KeyboardTheme) {
        let drawing = KeyboardDrawing(theme: theme)
        if !choices.isEmpty {
            popup.update(drawing.punctuation(choices, selected: selected), scale: scale)
        } else if let pressed {
            popup.update(drawing.bubble(pressed, layout: layout, shift: shift), scale: scale)
        } else {
            popup.clear()
        }
    }

    public func clearPopup() { popup.clear() }

    /// Drop ink that cannot be seen: the letters behind the 123 page and the scroll prefetch.
    /// The keys behind the panel stay, because closing it shows them without drawing again.
    public func releaseHidden(strip stripVisible: CGRect, panel panelVisible: CGRect) {
        if letters.root.isHidden {
            letters.clear()
            letterStyle = nil
        }
        strip.updateVisible(stripVisible, prefetch: false)
        panel.updateVisible(panelVisible, prefetch: false)
    }

    public func clear() {
        letters.clear()
        symbols.clear()
        comma.clear()
        bar.clear()
        filters.clear()
        popup.clear()
        strip.clear()
        panel.clear()
        letterStyle = nil
        symbolStyle = nil
        commaStyle = nil
    }
}

public struct KeyboardLayerUsage {
    public var pixels: UInt64 = 0
    public var layers: UInt64 = 0

    public init(root: CALayer) {
        count(root)
    }

    private mutating func count(_ layer: CALayer) {
        layers += 1
        if layer.contents != nil {
            let width = (layer.bounds.width * layer.contentsScale).rounded()
            let height = (layer.bounds.height * layer.contentsScale).rounded()
            pixels += UInt64(width * height)
        }
        for child in layer.sublayers ?? [] { count(child) }
    }
}
