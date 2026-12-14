import AppKit
import FusionKit

final class CandidatePanel: NSPanel {
    private let canvas = CandidateCanvas()
    private let visibleFrame: (CGRect) -> CGRect?
    private var placement = CandidatePlacement()
    private var cachedCaret: CGRect?
    private var hintTimer: Timer?

    init(visibleFrame: @escaping (CGRect) -> CGRect? = CandidatePanel.visibleScreenFrame) {
        self.visibleFrame = visibleFrame
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isFloatingPanel = true
        hidesOnDeactivate = false
        collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary, .transient, .ignoresCycle]
        canvas.wantsLayer = true
        contentView = canvas
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    func action(for key: Key, session: Session) throws -> CandidateKeyAction? {
        try canvas.layout?.action(for: key, session: session)
    }

    var hasVisibleCandidates: Bool {
        isVisible && canvas.layout?.range.isEmpty == false
    }

    var visibleLayout: CandidateLayout? { isVisible ? canvas.layout : nil }
    var visibleComposition: Composition? { isVisible ? canvas.composition : nil }
    var displayedHint: ModeHint? { canvas.hint?.mode }

    var displayedFirstIndex: Int? {
        guard isVisible, let layout = canvas.layout, layout.subpage > 0 else { return nil }
        return layout.candidateIndex(forSlot: 0)
    }

    func show(composition: Composition, size: CandidateSize, notesPossible: Bool, incognito: Bool, memoryWarning: Bool,
              caret: CGRect, clientLevel: Int, subpage: Int, onSelect: @escaping (Int) -> Void) {
        guard let (anchor, available) = screenPosition(caret) else { return }
        stopHint()
        ignoresMouseEvents = false
        let layout = CandidateRenderer.layout(
            composition, size: size, maxWidth: available.width,
            retainedWidth: placement.retainedWidth(on: available), notesPossible: notesPossible,
            subpage: subpage, incognito: incognito, memoryWarning: memoryWarning
        )
        let redraw = canvas.composition != composition || canvas.layout?.size != layout.size
            || canvas.layout?.range != layout.range || canvas.layout?.incognito != incognito
            || canvas.layout?.memoryWarning != memoryWarning
        canvas.composition = composition
        canvas.layout = layout
        canvas.onSelect = onSelect
        if redraw { canvas.needsDisplay = true }
        present(layout.size, anchor: anchor, available: available, clientLevel: clientLevel)
    }

    func showModeHint(_ mode: ModeHint, size: CandidateSize, caret: CGRect, clientLevel: Int) {
        endComposition()
        guard let (anchor, available) = screenPosition(caret) else { return }
        canvas.hint = (mode, size)
        canvas.needsDisplay = true
        ignoresMouseEvents = true
        present(CandidateRenderer.modeHintSize(mode, size: size), anchor: anchor,
                available: available, clientLevel: clientLevel)
        hintTimer = Timer.scheduledTimer(withTimeInterval: mode.duration, repeats: false) { [weak self] _ in
            self?.endComposition()
        }
    }

    private func screenPosition(_ caret: CGRect) -> (anchor: CGRect, available: CGRect)? {
        let anchor: CGRect
        if caret.origin.x.isFinite && caret.origin.y.isFinite && caret.height.isFinite && caret.height > 0 {
            anchor = caret
        } else if let cachedCaret {
            anchor = cachedCaret
        } else {
            let mouse = NSEvent.mouseLocation
            anchor = CGRect(x: mouse.x, y: mouse.y, width: 1, height: 16)
        }
        guard let available = visibleFrame(anchor) else { return nil }
        cachedCaret = anchor
        return (anchor, available.insetBy(dx: 4, dy: 4))
    }

    private static func visibleScreenFrame(_ anchor: CGRect) -> CGRect? {
        let screen = NSScreen.screens.first { $0.frame.contains(CGPoint(x: anchor.midX, y: anchor.midY)) }
            ?? NSScreen.screens.first { $0.frame.intersects(anchor) }
            ?? NSScreen.main
        return screen?.visibleFrame
    }

    private func present(_ size: CGSize, anchor: CGRect, available: CGRect, clientLevel: Int) {
        let target = placement.frame(caret: anchor, screen: available, requested: size)
        let newLevel = NSWindow.Level(rawValue: max(NSWindow.Level.floating.rawValue, clientLevel + 1))
        if level != newLevel { level = newLevel }
        if frame != target { setFrame(target, display: false) }
        if !isVisible { orderFrontRegardless() }
    }

    private func stopHint() {
        if hintTimer != nil { placement = CandidatePlacement() }
        hintTimer?.invalidate()
        hintTimer = nil
        canvas.hint = nil
    }

    func hide() {
        stopHint()
        if isVisible { orderOut(nil) }
    }

    func endComposition() {
        hide()
        placement = CandidatePlacement()
        cachedCaret = nil
        canvas.reset()
    }
}

private final class CandidateCanvas: NSView {
    var composition: Composition?
    var layout: CandidateLayout?
    var onSelect: ((Int) -> Void)?
    var hint: (mode: ModeHint, size: CandidateSize)?
    private var hover: Int?
    private var tracking: NSTrackingArea?

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: .zero, options: [.inVisibleRect, .activeAlways, .mouseMoved, .mouseEnteredAndExited],
                                  owner: self, userInfo: nil)
        tracking = area
        addTrackingArea(area)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.clear(bounds)
        effectiveAppearance.performAsCurrentDrawingAppearance {
            let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            let accent = NSColor.controlAccentColor.usingColorSpace(.sRGB)?.cgColor
            let palette = CandidatePalette(dark: dark, accent: accent)
            if let hint {
                CandidateRenderer.drawModeHint(hint.mode, size: hint.size, palette: palette, in: context)
            } else if let composition, let layout {
                CandidateRenderer.draw(composition, layout: layout, width: bounds.width,
                                       palette: palette, hover: hover, in: context)
            }
        }
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    private func index(at event: NSEvent) -> Int? {
        let point = convert(event.locationInWindow, from: nil)
        return layout?.cells.firstIndex { $0.frame.contains(point) }
    }

    override func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }

    override func mouseMoved(with event: NSEvent) {
        let next = index(at: event)
        if hover != next {
            hover = next
            needsDisplay = true
        }
    }

    override func mouseExited(with event: NSEvent) {
        hover = nil
        needsDisplay = true
    }

    override func mouseDown(with event: NSEvent) {
        if let slot = index(at: event), let index = layout?.candidateIndex(forSlot: slot) { onSelect?(index) }
    }

    func reset() {
        composition = nil
        layout = nil
        onSelect = nil
        hover = nil
    }
}
