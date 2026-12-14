import UIKit
import UIKit.UIGestureRecognizerSubclass
import os.log
import FusionKit
import KeyboardKit

final class KeyboardView: UIView, UIScrollViewDelegate {
    struct Regions: OptionSet {
        let rawValue: UInt8
        static let area = Self(rawValue: 1 << 0)
        static let comma = Self(rawValue: 1 << 1)
        static let bar = Self(rawValue: 1 << 2)
        static let popup = Self(rawValue: 1 << 3)

        var names: String {
            let labels: [(Self, String)] = [(.area, "area"), (.comma, "comma"), (.bar, "bar"), (.popup, "popup")]
            return isEmpty ? "none" : labels.filter { contains($0.0) }.map(\.1).joined(separator: ",")
        }
    }

    struct Frame: Equatable {
        let viewport: KeyboardViewport
        let dark: Bool
        let overlay: KeyboardOverlay
        let panel: KeyboardPanel
    }

    @MainActor
    private final class ViewportDisplayLinkTarget: NSObject {
        weak var view: KeyboardView?

        init(_ view: KeyboardView) { self.view = view }

        @objc func tick(_ link: CADisplayLink) {
            guard let view else { link.invalidate(); return }
            view.confirmViewport()
        }
    }

    var onKey: ((KeyboardKey, TimeInterval, Bool, Bool) -> Void)?
    var onPressSubmitted: ((TimeInterval, TimeInterval) -> Void)?
    var onReleaseHeldShift: ((TimeInterval) -> Void)?
    var onRestorePanel: ((KeyboardPanel) -> Void)?
    var onBar: ((BarAction) -> Void)?
    var onCandidate: ((Int, TimeInterval) -> Void)?
    var onMoreCandidates: (() -> Void)?
    var canBeginCursor: (() -> Bool)?
    var onCursorBegan: ((CGFloat, TimeInterval) -> Void)?
    var onCursorMoved: ((CGFloat, TimeInterval) -> Void)?
    var onCursorEnded: ((Bool) -> Void)?
    var onFrameDrawn: ((Frame, Regions, Regions, TimeInterval, TimeInterval) -> Void)?
    let globeButton = UIButton(type: .custom)

    var keyState = KeyState()
    var english = false
    var comma = "，"
    var punctuationTitles: [Unicode.Scalar: String] = [:]
    var hasGlobe = false
    var returnTitle = ""
    var dark = false
    var composition: Composition?
    var settings = Settings()
    var warning: String?
    var overlay = KeyboardOverlay.keys
    var expandedItems: [CandidateItem] = []
    var expandedRevision = 0
    var hasMoreCandidates = false
    var targetHeight: CGFloat = 0 {
        didSet { if oldValue != targetHeight { invalidateViewport() } }
    }
    var transitioning = false {
        didSet {
            if transitioning { invalidateViewport() }
            else { reload() }
        }
    }
    private var drawingEnabled = false

    private static let lightTheme = KeyboardTheme(dark: false)
    private static let darkTheme = KeyboardTheme(dark: true)

    private struct BarStyle: Equatable {
        let hasCandidates: Bool
        let warning: String?
        let overlay: KeyboardOverlay
        let dark: Bool
    }

    private struct PopupStyle: Equatable {
        let pressed: KeyFrame?
        let choices: [KeyFrame]
        let selected: KeyboardKey?
        let dark: Bool
    }

    private var touchTracker = TouchTracker<ObjectIdentifier>()
    private var touchTimers: [ObjectIdentifier: Timer] = [:]
    private var layout: KeyboardLayout?
    private var bar: BarLayout?
    private var panelLayout: CandidatePanelLayout?
    private var grid: CandidateLayout?
    private var strip: CandidateLayout?
    private var theme: KeyboardTheme { dark ? Self.darkTheme : Self.lightTheme }
    private var layers: KeyboardLayers?
    private var stripScroll: UIScrollView?
    private var panelScroll: UIScrollView?
    private var keyStyle: KeyAreaStyle?
    private var barStyle: BarStyle?
    private var popupStyle: PopupStyle?
    private var lastComma: String?
    private var lastPunctuationTitles: [Unicode.Scalar: String] = [:]
    private var lastComposition: Composition?
    private var lastExpandedItemsCount = 0
    private var lastExpandedRevision = 0
    private var loadingMoreScheduled = false
    private var viewport: KeyboardViewport?
    private var viewportGate = KeyboardViewportGate()
    private var displayLink: CADisplayLink?
    private var updatingLayers = false
    private var keyHaptics: UIImpactFeedbackGenerator?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        // The host passes touches on fully transparent pixels through to the system keyboard
        // backdrop, so the gaps between keys would swallow taps. A 1% tint keeps the system
        // material visible while every point of the keyboard still receives touches.
        backgroundColor = UIColor(white: 0, alpha: 0.01)
        isMultipleTouchEnabled = true
        addSubview(globeButton)
        globeButton.isHidden = true
        globeButton.accessibilityLabel = "切换键盘"
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        reload()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        reload()
    }

    var isLandscape: Bool {
        if let scene = window?.windowScene {
            let orientation = scene.effectiveGeometry.interfaceOrientation
            if orientation.isLandscape { return true }
            if orientation.isPortrait { return false }
            let size = scene.screen.bounds.size
            if size.width != size.height { return size.width > size.height }
        }
        return traitCollection.verticalSizeClass == .compact
    }

    var preferredHeight: CGFloat {
        let compact = traitCollection.userInterfaceIdiom == .pad
            ? traitCollection.verticalSizeClass == .compact : isLandscape
        return KeyboardLayout.height(compactHeight: compact)
    }

    private var matchingViewport: KeyboardViewport? {
        guard drawingEnabled, !transitioning, window != nil, targetHeight == preferredHeight, let superview
        else { return nil }
        return KeyboardViewport(size: bounds.size, hostWidth: superview.bounds.width,
                                targetHeight: targetHeight, scale: max(1, traitCollection.displayScale))
    }

    func reload() {
        let proposed = matchingViewport
        if let proposed, proposed == viewport {
            autoreleasepool { render(in: proposed) }
            return
        }
        if viewport != nil { invalidateViewport() }
        viewportGate.layoutChanged(to: proposed)
        guard proposed != nil else {
            stopDisplayLink()
            return
        }
        guard displayLink == nil else { return }
        let target = ViewportDisplayLinkTarget(self)
        let link = CADisplayLink(target: target, selector: #selector(ViewportDisplayLinkTarget.tick(_:)))
        displayLink = link
        link.add(to: .main, forMode: .common)
    }

    private func confirmViewport() {
        guard let proposed = matchingViewport else {
            reload()
            return
        }
        guard viewportGate.confirmFrame(proposed) else { return }
        stopDisplayLink()
        viewport = proposed
        autoreleasepool { render(in: proposed) }
    }

    private func stopDisplayLink() {
        displayLink?.invalidate()
        displayLink = nil
    }

    private func render(in viewport: KeyboardViewport) {
        let size = viewport.size
        let style = KeyAreaStyle(size: size, scale: viewport.scale, dark: dark,
                                 state: keyState, english: english, globe: hasGlobe, returnTitle: returnTitle,
                                 scheme: settings.scheme)
        let appearanceChanged = keyStyle?.dark != dark
        let overlayChanged = overlay != barStyle?.overlay
        let keysChanged = style != keyStyle || punctuationTitles != lastPunctuationTitles
        if keysChanged || comma != lastComma {
            layout = KeyboardLayout(size: size, state: keyState, english: english,
                                    globe: hasGlobe, returnTitle: returnTitle, comma: comma, scheme: settings.scheme,
                                    punctuationTitles: punctuationTitles)
            if let globe = layout?.keys.first(where: { $0.key == .globe }) { globeButton.frame = globe.hit }
        }
        guard let layout else { return }

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        updatingLayers = true
        let layers: KeyboardLayers
        let newViewport = self.layers == nil
        if let existing = self.layers {
            layers = existing
        } else {
            layers = KeyboardLayers(viewport: viewport)
            layer.insertSublayer(layers.root, at: 0)
            layer.addSublayer(layers.popupRoot)
            self.layers = layers
        }

        var drawn: Regions = []
        let showsKeys = overlay == .keys
        if keysChanged {
            if layers.updateKeys(layout, state: keyState, theme: theme) { drawn.insert(.area) }
        }
        if style != keyStyle || comma != lastComma {
            if layers.updateComma(layout, theme: theme) { drawn.insert(.comma) }
        }
        if newViewport && touchTracker.cursorActive { layers.setCursorActive(true) }
        keyStyle = style
        lastComma = comma
        lastPunctuationTitles = punctuationTitles
        globeButton.isHidden = !showsKeys || !hasGlobe
        if overlayChanged {
            layers.setOverlay(overlay)
            drawn.insert(.area)
        }

        let barStarted = ProcessInfo.processInfo.systemUptime
        let active = composition?.isActive == true
        let hasCandidates = composition?.candidates.isEmpty == false
        let nextBar = BarStyle(hasCandidates: hasCandidates, warning: warning, overlay: overlay, dark: dark)
        let bar = BarLayout(width: size.width, hasCandidates: hasCandidates, overlay: overlay)
        self.bar = bar
        if nextBar != barStyle {
            layers.updateBar(bar, expanded: !showsKeys, warning: warning, theme: theme)
            drawn.insert(.bar)
        }
        let compositionChanged = composition != lastComposition
        if !hasCandidates {
            if strip != nil {
                strip = nil
                layers.strip.clear()
                stripScroll?.isHidden = true
                stripScroll?.contentSize = .zero
                drawn.insert(.bar)
            }
        } else if strip == nil || compositionChanged || appearanceChanged || overlayChanged {
            let stripScroll = stripScroll ?? makeScrollView(content: layers.strip.root, panel: false)
            self.stripScroll = stripScroll
            stripScroll.isHidden = false
            stripScroll.isScrollEnabled = showsKeys
            stripScroll.frame = bar.content
            let items = composition?.candidates.map(CandidateItem.init) ?? []
            let strip = CandidateLayout(items: items, width: bar.content.width, theme: theme,
                                        highlightFirst: active, headerNotes: !showsKeys)
            self.strip = strip
            let width: CGFloat
            if showsKeys { width = strip.size.width }
            else { width = min(strip.size.width, strip.cells[strip.fittingCount(in: bar.content.width) - 1].frame.maxX) }
            stripScroll.contentSize = CGSize(width: width, height: strip.size.height)
            if !showsKeys { stripScroll.frame.size.width = min(width, bar.content.width) }
            if compositionChanged || overlayChanged { stripScroll.contentOffset = .zero }
            // Rasterize the visible strip during typing. Scrolling extends the raster window.
            layers.updateCandidates(strip, visible: stripScroll.bounds, expanded: false, theme: theme, prefetch: !showsKeys)
            drawn.insert(.bar)
        }
        let barTime = ProcessInfo.processInfo.systemUptime - barStarted
        if showsKeys {
            if panelScroll != nil { releasePanel() }
        } else if panelScroll == nil || appearanceChanged || overlayChanged || compositionChanged
                    || expandedRevision != lastExpandedRevision || expandedItems.count != lastExpandedItemsCount {
            updatePanel(in: layout.keyArea, layers: layers,
                        resetScroll: overlayChanged || expandedRevision != lastExpandedRevision)
            drawn.insert(.area)
        }
        lastExpandedItemsCount = expandedItems.count
        lastExpandedRevision = expandedRevision
        lastComposition = composition
        barStyle = nextBar
        if updatePresses() { drawn.insert(.popup) }
        updatingLayers = false
        CATransaction.commit()

        // An action can leave the bar unchanged. Its current contents are still ready for this key.
        let frame = Frame(viewport: viewport, dark: dark, overlay: overlay, panel: keyState.panel)
        onFrameDrawn?(frame, drawn, newViewport ? [.area, .bar] : [], ProcessInfo.processInfo.systemUptime, barTime)
        requestMoreIfNeeded()
    }

    func resumeDrawing() {
        drawingEnabled = true
    }

    func suspendDrawing() {
        drawingEnabled = false
        invalidateViewport()
        composition = nil
        CandidateLayout.releaseCaches()
        // Submit the cleared layer tree while the keyboard still has its host window.
        CATransaction.flush()
    }

    /// Memory is short: drop what the next draw can rebuild and keep everything on screen.
    func releaseCaches() {
        if let layers {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            layers.releaseHidden(strip: stripScroll?.bounds ?? .zero, panel: panelScroll?.bounds ?? .zero)
            CATransaction.commit()
        }
        CandidateLayout.releaseCaches()
    }

    private func invalidateViewport() {
        stopDisplayLink()
        viewportGate.layoutChanged(to: nil)
        viewport = nil

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layers?.clear()
        layers?.root.removeFromSuperlayer()
        layers?.popupRoot.removeFromSuperlayer()
        layers = nil
        resetTouches()
        keyStyle = nil
        layout = nil
        bar = nil
        barStyle = nil
        strip = nil
        lastComposition = nil
        stripScroll?.delegate = nil
        stripScroll?.removeFromSuperview()
        stripScroll = nil
        releasePanel()
        globeButton.isHidden = true
        CATransaction.commit()
    }

    var layerUsage: KeyboardLayerUsage { KeyboardLayerUsage(root: layer) }

    func isDisplaying(_ frame: Frame) -> Bool {
        viewport == frame.viewport && matchingViewport == frame.viewport && dark == frame.dark
            && overlay == frame.overlay && keyState.panel == frame.panel
    }

    private func releasePanel() {
        grid = nil
        panelLayout = nil
        layers?.panel.root.removeFromSuperlayer()
        panelScroll?.delegate = nil
        panelScroll?.removeFromSuperview()
        panelScroll = nil
    }

    private func makeScrollView(content: CALayer, panel: Bool) -> UIScrollView {
        let scroll = UIScrollView()
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.showsVerticalScrollIndicator = panel
        scroll.showsHorizontalScrollIndicator = false
        scroll.isDirectionalLockEnabled = !panel
        scroll.clipsToBounds = true
        scroll.layer.insertSublayer(content, at: 0)
        scroll.delegate = self
        let action = panel ? #selector(tapPanel(_:)) : #selector(tapStrip(_:))
        scroll.addGestureRecognizer(CandidateTap(target: self, action: action))
        insertSubview(scroll, belowSubview: globeButton)
        return scroll
    }

    private func updatePanel(in frame: CGRect, layers: KeyboardLayers, resetScroll: Bool) {
        let panel = CandidatePanelLayout(area: frame, selected: composition?.forcedLanguage ?? .auto,
                                         active: composition?.isActive == true,
                                         japanese: settings.japanese, english: settings.english)
        let panelScroll = panelScroll ?? makeScrollView(content: layers.panel.root, panel: true)
        self.panelScroll = panelScroll
        panelScroll.frame = panel.list
        panelLayout = panel
        layers.updateFilters(panel, theme: theme)
        let skip = strip?.fittingItems(in: bar?.content.width ?? 0) ?? 0
        let grid = CandidateLayout(items: expandedItems, width: panel.list.width, theme: theme, grid: true, skip: skip)
        self.grid = grid
        panelScroll.contentSize = grid.size
        if resetScroll { panelScroll.contentOffset = .zero }
        layers.updateCandidates(grid, visible: panelScroll.bounds, expanded: true, theme: theme)
    }

    private func requestMoreIfNeeded() {
        guard !loadingMoreScheduled, hasMoreCandidates, let panelScroll,
              panelScroll.bounds.maxY + 45 >= panelScroll.contentSize.height else { return }
        let revision = expandedRevision
        loadingMoreScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.loadingMoreScheduled = false
            if self.expandedRevision == revision, self.overlay == .candidates, self.hasMoreCandidates {
                self.onMoreCandidates?()
            } else {
                self.requestMoreIfNeeded()
            }
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard let layers, !updatingLayers else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        autoreleasepool {
            if scrollView === stripScroll { layers.strip.updateVisible(scrollView.bounds) }
            if scrollView === panelScroll { layers.panel.updateVisible(scrollView.bounds) }
        }
        CATransaction.commit()
        if scrollView === panelScroll { requestMoreIfNeeded() }
    }

    @objc private func tapStrip(_ gesture: CandidateTap) {
        guard let stripScroll else { return }
        let point = gesture.location(in: stripScroll)
        if let cell = strip?.cells.first(where: { $0.frame.contains(point) }) { onCandidate?(cell.index, gesture.endedAt) }
    }

    @objc private func tapPanel(_ gesture: CandidateTap) {
        guard let panelScroll else { return }
        let point = gesture.location(in: panelScroll)
        if let cell = grid?.cells.first(where: { $0.frame.contains(point) }) { onCandidate?(cell.index, gesture.endedAt) }
    }

    // A punctuation menu floats above the scrollers and can receive the next tap.
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        if touchTracker.cursorActive || !touchTracker.choices.isEmpty { return bounds.contains(point) ? self : nil }
        return super.hitTest(point, with: event)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
        track(.began, touches)
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
        track(.moved, touches)
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
        track(.ended, touches)
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
        track(.cancelled, touches)
    }

    func globeTouchDown(at time: TimeInterval) {
        playKeyHaptic()
        let effects = touchTracker.globeBegan(at: time)
        guard !effects.isEmpty else { return }
        apply(effects)
        invalidatePresses()
    }

    private var touchLayout: KeyboardLayout? { drawingEnabled && overlay == .keys ? layout : nil }
    var isSlidingCursor: Bool { touchTracker.cursorActive }

    func prepareKeyHaptics(enabled: Bool) {
        keyHaptics = enabled ? UIImpactFeedbackGenerator(style: .light) : nil
        keyHaptics?.prepare()
    }

    private func playKeyHaptic() {
        keyHaptics?.impactOccurred()
        keyHaptics?.prepare()
    }

    private func track(_ phase: TouchTracker<ObjectIdentifier>.Phase, _ touches: Set<UITouch>) {
        // UIKit delivers each phase on the main thread. Keep all delivered touches, even
        // after a slow key callback, and order contacts within a batch by event time.
        let samples = touches.map { (id: ObjectIdentifier($0), time: $0.timestamp, point: $0.location(in: self)) }
        for sample in samples.sorted(by: {
            if $0.time != $1.time { return $0.time < $1.time }
            return UInt(bitPattern: $0.id) < UInt(bitPattern: $1.id)
        }) {
            let startedOnKey = phase == .began && touchTracker.choices.isEmpty
                && !touchTracker.cursorActive
                && touchLayout?.frame(at: sample.point) != nil
            let effects = touchTracker.handle(phase, id: sample.id, point: sample.point, time: sample.time,
                                              layout: touchLayout, bar: bar, panel: panelLayout)
            if startedOnKey {
                TouchTracker<ObjectIdentifier>.deliverPress(effects, submitFeedback: {
                    self.invalidatePresses()
                    CATransaction.flush()
                    self.onPressSubmitted?(sample.time, ProcessInfo.processInfo.systemUptime)
                    self.playKeyHaptic()
                }, apply: apply)
            } else {
                apply(effects)
            }
        }
        invalidatePresses()
    }

    func resetTouches() {
        let effects = touchTracker.reset()
        apply(effects)
        invalidatePresses()
    }

    private func apply(_ effects: [TouchTracker<ObjectIdentifier>.Effect]) {
        for effect in effects {
            switch effect {
            case .key(let key, let time, let repeating, let heldShift): onKey?(key, time, repeating, heldShift)
            case .releaseHeldShift(let time): onReleaseHeldShift?(time)
            case .restorePanel(let panel): onRestorePanel?(panel)
            case .bar(let action): onBar?(action)
            case .scheduleTimer(let id, let delay): schedule(id, after: delay)
            case .cancelTimer(let id): touchTimers.removeValue(forKey: id)?.invalidate()
            case let .cursorBegan(x, time):
                updateCursorTint()
                playKeyHaptic()
                onCursorBegan?(x, time)
            case let .cursorMoved(x, time): onCursorMoved?(x, time)
            case .cursorEnded(let cancelled):
                updateCursorTint()
                onCursorEnded?(cancelled)
            case .summary(let report):
                os_log("touches n=%{public}d keys=%{public}d dropped_outside=%{public}d cancelled=%{public}d during_menu=%{public}d",
                       log: keyboardLog, type: .default, report.touches, report.keys, report.droppedOutside,
                       report.cancelled, report.duringMenu)
            }
        }
    }

    private func schedule(_ id: ObjectIdentifier, after delay: TimeInterval) {
        // A key callback can reset the tracker when the host changes.
        guard touchTracker.needsTimer(for: id) else { return }
        let timer = Timer(fire: Date(timeIntervalSinceNow: delay), interval: 0, repeats: false) { [weak self] timer in
            guard let self, self.touchTimers[id] === timer else { return }
            self.touchTimers.removeValue(forKey: id)
            let effects = self.touchTracker.fireTimer(for: id, at: ProcessInfo.processInfo.systemUptime,
                                                      layout: self.touchLayout, englishPunctuation: self.comma == ",",
                                                      canStartCursor: self.canBeginCursor?() == true)
            self.apply(effects)
            self.invalidatePresses()
        }
        touchTimers[id] = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    private func invalidatePresses() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        autoreleasepool { _ = updatePresses() }
        CATransaction.commit()
    }

    private func updateCursorTint() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layers?.setCursorActive(touchTracker.cursorActive)
        CATransaction.commit()
    }

    @discardableResult
    private func updatePresses() -> Bool {
        guard drawingEnabled, overlay == .keys, let layout, let layers else {
            let hadPopup = popupStyle != nil
            layers?.clearPopup()
            popupStyle = nil
            return hadPopup
        }
        let pressed = touchTracker.pressed.flatMap { key in layout.keys.first { $0.key == key } }
        let alternatives = touchTracker.choices
        let alternative = touchTracker.selected
        let next = PopupStyle(pressed: pressed, choices: alternatives, selected: alternative, dark: dark)
        guard next != popupStyle else { return false }
        if pressed == nil, alternatives.isEmpty {
            let hadPopup = popupStyle != nil
            layers.clearPopup()
            popupStyle = nil
            return hadPopup
        }
        layers.updatePopup(pressed: pressed, layout: layout, choices: alternatives, selected: alternative, shift: keyState.shift, theme: theme)
        popupStyle = next
        return true
    }
}

private final class CandidateTap: UITapGestureRecognizer {
    private(set) var endedAt: TimeInterval = 0

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        endedAt = touches.max(by: { $0.timestamp < $1.timestamp })?.timestamp ?? event.timestamp
        super.touchesEnded(touches, with: event)
    }
}
