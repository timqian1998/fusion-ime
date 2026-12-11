#if os(macOS)
import AppKit
import CoreGraphics
import Foundation
import FusionKit
import ImageIO
import QuartzCore
import SwiftUI
import UniformTypeIdentifiers

extension KeyboardDiagnostics {
    @MainActor
    public static func screenshots(dictionary: URL, destination: URL) throws {
        let harness = Harness(dictionary: dictionary, settings: AppPreferences.defaults)
        guard !harness.typing.dictionaryFailed else { throw Failure("dictionary unavailable") }
        try FileManager.default.createDirectory(at: destination, withIntermediateDirectories: true)
        for dark in [false, true] {
            let style = dark ? "dark" : "light"
            let theme = KeyboardTheme(dark: dark)
            for scene in ["idle", "zhongguo", "ni", "expanded", "expanded-notes", "prediction",
                          "123", "key-preview", "japanese", "landscape"] {
                harness.reset()
                var overlay = KeyboardOverlay.keys
                switch scene {
                case "zhongguo", "landscape": harness.type("zhongguo")
                case "ni": harness.type("ni")
                case "expanded":
                    harness.type("zhongguo")
                    overlay = .candidates
                case "expanded-notes":
                    harness.type("nihongo")
                    overlay = .candidates
                case "prediction", "123":
                    harness.type("zhongguo")
                    harness.press(.space)
                    if scene == "123" { harness.press(.numbers) }
                case "japanese":
                    harness.type("nihongo")
                    harness.send(.filter(.japanese))
                    guard harness.typing.composition?.forcedLanguage == .japanese else { throw Failure("Japanese filter") }
                    overlay = .candidates
                default: break
                }
                try screenshot(scene: scene, theme: theme, harness: harness, overlay: overlay,
                               to: destination.appendingPathComponent("\(scene)-\(style).png"))
            }
        }
        try fuzzyScreenshot(to: destination.appendingPathComponent("fuzzy-settings-light.png"))
    }

    @MainActor
    private static func fuzzyScreenshot(to url: URL) throws {
        let preview = VStack(spacing: 0) {
            Text("模糊音").font(.headline).padding()
            FuzzySettingsView(enabled: .constant(["z-zh", "an-ang", "fu-hu"])) { _, _ in }
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .environment(\.colorScheme, .light)
        let host = NSHostingView(rootView: preview)
        host.frame = CGRect(x: 0, y: 0, width: 402, height: 940)
        host.appearance = NSAppearance(named: .aqua)
        host.layoutSubtreeIfNeeded()
        guard let bitmap = host.bitmapImageRepForCachingDisplay(in: host.bounds) else {
            throw Failure("fuzzy settings preview bitmap")
        }
        host.cacheDisplay(in: host.bounds, to: bitmap)
        guard let png = bitmap.representation(using: .png, properties: [:]) else {
            throw Failure("fuzzy settings preview PNG")
        }
        try png.write(to: url)
    }

    private static func screenshot(scene: String, theme: KeyboardTheme, harness: Harness, overlay: KeyboardOverlay,
                                   to url: URL) throws {
        let size = KeyboardLayout.fittingSize(width: scene == "landscape" ? 724 : 402,
                                              compactHeight: scene == "landscape")
        let scale = 3
        guard let context = CGContext(data: nil, width: Int(size.width) * scale, height: Int(size.height) * scale,
                                      bitsPerComponent: 8, bytesPerRow: 0,
                                      space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else {
            throw Failure("screenshot context")
        }
        context.translateBy(x: 0, y: size.height * CGFloat(scale))
        context.scaleBy(x: CGFloat(scale), y: -CGFloat(scale))
        // Stand in for the host's material in this offscreen render. The keyboard layer tree is transparent.
        let backdrop: CGFloat = theme.dark ? 0.10 : 0.89
        context.setFillColor(gray: backdrop, alpha: 1)
        context.fill(CGRect(origin: .zero, size: size))

        let settings = harness.typing.settings
        // The Face ID reference device has its keyboard-switch key below this surface.
        let layout = KeyboardLayout(size: size, state: harness.keys, english: false, globe: false, returnTitle: "",
                                    comma: harness.typing.commaTitle(before: harness.host.beforeInput), scheme: settings.scheme)
        let composition = harness.typing.composition
        let active = composition?.isActive == true
        let items = harness.candidates.map(CandidateItem.init)
        let bar = BarLayout(width: size.width, hasCandidates: !items.isEmpty, overlay: overlay)
        let viewport = KeyboardViewport(size: size, hostWidth: size.width, targetHeight: size.height,
                                        scale: CGFloat(scale))!
        let layers = KeyboardLayers(viewport: viewport)
        layers.setOverlay(overlay)
        layers.updateKeys(layout, state: harness.keys, theme: theme)
        layers.updateComma(layout, theme: theme)
        layers.updateBar(bar, expanded: overlay == .candidates, warning: nil, theme: theme)

        let strip = CandidateLayout(items: items, width: bar.content.width, theme: theme,
                                    highlightFirst: active, headerNotes: overlay == .candidates)
        let count = strip.fittingCount(in: bar.content.width)
        var stripFrame = bar.content
        if overlay == .candidates, count > 0 { stripFrame.size.width = min(stripFrame.width, strip.cells[count - 1].frame.maxX) }
        layers.root.addSublayer(clipped(layers.strip.root, in: stripFrame))
        layers.updateCandidates(strip, visible: CGRect(origin: .zero, size: stripFrame.size), expanded: false, theme: theme)
        if overlay == .candidates {
            var expanded = items
            while let page = harness.typing.composition?.page, page.hasNext, expanded.count < 45 {
                guard harness.typing.goToPage(page.index + 1, host: harness.host) else { break }
                expanded += harness.candidates.map(CandidateItem.init)
            }
            let panel = CandidatePanelLayout(area: layout.keyArea, selected: composition?.forcedLanguage ?? .auto,
                                             active: active, japanese: settings.japanese, english: settings.english)
            layers.root.addSublayer(clipped(layers.panel.root, in: panel.list))
            let grid = CandidateLayout(items: expanded, width: panel.list.width, theme: theme, grid: true,
                                       skip: strip.fittingItems(in: bar.content.width))
            layers.updateCandidates(grid, visible: CGRect(origin: .zero, size: panel.list.size), expanded: true, theme: theme)
            layers.updateFilters(panel, theme: theme)
        }
        if scene == "key-preview", let key = layout.keys.first(where: { $0.key == .letter("q") }) {
            layers.root.addSublayer(layers.popupRoot)
            layers.updatePopup(pressed: key, layout: layout, choices: [], selected: nil, theme: theme)
        }
        renderLayers(layers.root, in: context)
        guard let image = context.makeImage(),
              let out = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
            throw Failure("PNG output")
        }
        CGImageDestinationAddImage(out, image, nil)
        guard CGImageDestinationFinalize(out) else { throw Failure("PNG write") }
    }

    private static func clipped(_ content: CALayer, in frame: CGRect) -> CALayer {
        let clip = CALayer()
        clip.frame = frame
        clip.masksToBounds = true
        clip.addSublayer(content)
        return clip
    }

    static func renderLayers(_ root: CALayer, in context: CGContext) {
        // macOS render(in:) expects a bottom-left origin for images. The screenshot
        // context is flipped to match the iOS layer geometry, so counterflip the ink.
        var images: [CALayer] = []
        func collect(_ layer: CALayer) {
            if layer.contents != nil { images.append(layer) }
            for child in layer.sublayers ?? [] { collect(child) }
        }
        collect(root)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for image in images { image.setAffineTransform(CGAffineTransform(scaleX: 1, y: -1)) }
        root.render(in: context)
        for image in images { image.setAffineTransform(.identity) }
        CATransaction.commit()
    }
}
#endif
