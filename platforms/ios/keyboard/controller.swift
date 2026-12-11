import UIKit
import Darwin
import os.log
import FusionKit
import KeyboardKit

let keyboardLog = OSLog(subsystem: "io.github.timqian1998.fusionime.ios", category: "keyboard")

@objc(FusionKeyboardController)
final class KeyboardController: UIInputViewController {
    private nonisolated static let supportDirectory = FileManager.default
        .urls(for: .applicationSupportDirectory, in: .userDomainMask).first
        .map { $0.appendingPathComponent("fusion-ime", isDirectory: true) }

    private static let sharedTyping = SharedTyping {
        let dictionary = Bundle(for: KeyboardController.self).bundleURL.appendingPathComponent("dict", isDirectory: true)
        let typing = Typing(dictionary: dictionary, directory: KeyboardController.supportDirectory,
                            groupContainer: { AppGroupProbe.container }) { issue in
            os_log("Keyboard error %{private}@", log: keyboardLog, type: .error, issue.rawValue)
        }
        os_log("Engine ready dictionary=%{public}d", log: keyboardLog, type: .default, typing.dictionaryFailed ? 0 : 1)
        return typing
    }

    private let instance = UUID().uuidString
    private let surface = KeyboardView(frame: .zero)
    private var heightConstraint: NSLayoutConstraint?
    private struct LayoutSample: Equatable {
        let size: CGSize
        let windowSize: CGSize
        let direction: String
        let targetHeight: CGFloat
    }
    private var lastLayout: LayoutSample?
    private var lastDrawnFrame: KeyboardView.Frame?
    private var rotationPending = false
    private let input = StartupInput()
    private var state = KeyState()
    private var overlay = KeyboardOverlay.keys
    private var expandedPages: [Composition] = []
    private var expandedRevision = 0
    private var hasMoreCandidates = false
    private var position: DocumentPosition?
    private weak var previousProxy: UITextDocumentProxy?
    private var markedStart: DocumentPosition?
    private var markedEnd: DocumentPosition?
    private var expectedEdit: (original: DocumentPosition, position: DocumentPosition, expiry: TimeInterval)?
    private var applyingHostEdits = false
    private var visible = false
    private var hostLifecycleReady = false
    private var appearance = KeyboardAppearance()
    private var hostDark: Bool?
    private var appearedAt: TimeInterval?
    private var appearanceNumber = 0
    private var reportedLearningStorage = false
    private var performance = KeyboardPerformance()
    private struct KeyDraw {
        let number: Int
        let started: TimeInterval
        let first: Bool
        let measured: Bool
        var engineTime: TimeInterval?
    }
    private var keyNumber = 0
    private var pendingKeys: [KeyDraw] = []
    private var keySamples: [Double] = []
    private var reportedFirstPress = false
    private var letterCount = 0
    private var reportedTypingFootprint = false
    private var typingIdle: Timer?
    private var maintenance: Timer?
    private var panelIdle: Timer?
    private var readingUpdate: Timer?
    private var readingKey: (number: Int, time: TimeInterval)?
    private var readingCadence = ReadingCadence()
    private var commitSamples: [Double] = []
    private var drawingCommit = false
    private var commitBarTime: TimeInterval?
    private var predictionFrame: CADisplayLink?
    private var pendingCommit: CommitSample?

    private enum CommitMethod: String {
        case space, candidate, digit, punctuation, enter

        init?(_ key: KeyboardKey) {
            switch key {
            case .space: self = .space
            case .digit: self = .digit
            case .comma, .symbol: self = .punctuation
            case .letter(let scalar) where Key(character: scalar).isPunctuation: self = .punctuation
            case .enter: self = .enter
            default: return nil
            }
        }
    }

    private struct CommitEvent {
        let method: CommitMethod
        let started: TimeInterval
    }

    private struct CommitSample {
        let event: CommitEvent
        let hostAt: TimeInterval
        let insertAt: TimeInterval?
        let engine: TimeInterval
        let learning: TimeInterval
        let insert: TimeInterval
        let mark: TimeInterval
        var prediction: TimeInterval = 0
        var predictionDrawnAt: TimeInterval?
        var barTime: TimeInterval?
    }

    deinit {
        typingIdle?.invalidate()
        maintenance?.invalidate()
        panelIdle?.invalidate()
        readingUpdate?.invalidate()
        predictionFrame?.invalidate()
        os_log("Keyboard controller deinit instance=%{public}@", log: keyboardLog, type: .default, instance)
    }

    override func viewDidLoad() {
        let started = ProcessInfo.processInfo.systemUptime
        super.viewDidLoad()
        surface.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(surface)
        let height = surface.heightAnchor.constraint(equalToConstant: surface.preferredHeight)
        height.priority = UILayoutPriority(999)
        heightConstraint = height
        surface.targetHeight = height.constant
        NSLayoutConstraint.activate([
            surface.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            surface.topAnchor.constraint(equalTo: view.topAnchor),
            surface.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            height,
        ])
        surface.registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitVerticalSizeClass.self,
                                         UITraitDisplayScale.self]) { [weak self] (_: KeyboardView, _) in
            self?.updateHeight()
            self?.render()
        }
        surface.onKey = { [weak self] key, time, repeating, heldShift in
            self?.tap(key, at: time, repeating: repeating, heldShift: heldShift)
        }
        surface.onPressSubmitted = { [weak self] start, end in
            self?.performance.recordPress(at: start, submittedAt: end)
        }
        surface.onReleaseHeldShift = { [weak self] time in
            guard let self else { return }
            let before = self.state.shift
            self.state.releaseHeldShift(pressedAt: time)
            if self.state.shift != before { self.render() }
        }
        surface.onRestorePanel = { [weak self] panel in
            self?.state.restorePanel(panel)
            self?.render()
        }
        surface.onBar = { [weak self] in self?.bar($0) }
        surface.onCandidate = { [weak self] in self?.selectCandidate($0, at: $1) }
        surface.onMoreCandidates = { [weak self] in self?.loadMoreCandidates() }
        surface.onFrameDrawn = { [weak self] in
            self?.frameDidDraw($0, drawn: $1, rebuilt: $2, barDrawnAt: $3, barTime: $4)
        }
        // UIKit owns both the tap and the long-press picker for this control.
        surface.globeButton.addTarget(self, action: #selector(trackInputModeKey(_:with:)), for: .allTouchEvents)

        Self.sharedTyping.load { [weak self] readyAt in
            guard let self else { return }
            os_log("Keyboard load instance=%{public}@ load_ms=%{public}.2f", log: keyboardLog, type: .default,
                   self.instance, max(0, readyAt - started) * 1000)
            self.refreshHost()
            self.render()
        }
        DispatchQueue.global(qos: .utility).async {
            let result = AppGroupProbe.check(in: AppGroupProbe.container)
            os_log("app_group container=%{public}d read=%{public}d write=%{public}d",
                   log: keyboardLog, type: .default, result.container ? 1 : 0, result.read ? 1 : 0, result.write ? 1 : 0)
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        let started = ProcessInfo.processInfo.systemUptime
        super.viewWillAppear(animated)
        Self.sharedTyping.begin(input) { [weak self] in self?.endAppearance() }
        visible = true
        performance = KeyboardPerformance()
        readingCadence = ReadingCadence()
        surface.prepareKeyHaptics(enabled: (try? AppPreferences(container: AppGroupProbe.container).loadKeyHaptics()) == true)
        appearanceNumber += 1
        appearedAt = started
        reportedFirstPress = false
        letterCount = 0
        reportedTypingFootprint = false
        updateHeight()
        surface.resumeDrawing()
        render()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard visible else { return }
        var changed = 0
        for recognizer in surface.window?.gestureRecognizers ?? [] where recognizer.delaysTouchesBegan {
            recognizer.delaysTouchesBegan = false
            changed += 1
        }
        os_log("edge_touches recognizers_changed=%{public}d", log: keyboardLog, type: .default, changed)
        performance.edgeTouchesRecognizersChanged += changed
        hostLifecycleReady = true
        refreshHost()
        render()
    }

    override func viewWillDisappear(_ animated: Bool) {
        endAppearance()
        super.viewWillDisappear(animated)
    }

    private func endAppearance() {
        guard visible else { return }
        checkHostChange()
        if let proxy = connectedProxy, let position,
           position.document == documentID(proxy), position.document != nil || previousProxy === proxy {
            finishForHostChange(proxy, preservingPendingReading: true)
        } else if let previousProxy, let document = position?.document, documentID(previousProxy) == document {
            finishForHostChange(previousProxy)
        } else {
            finishForHostChange(nil)
        }
        visible = false
        Self.sharedTyping.end(input)
        hostLifecycleReady = false
        appearance = KeyboardAppearance()
        hostDark = nil
        surface.hasGlobe = false
        surface.returnTitle = ""
        position = nil
        previousProxy = nil
        expectedEdit = nil
        markedStart = nil
        markedEnd = nil
        appearedAt = nil
        lastLayout = nil
        lastDrawnFrame = nil
        rotationPending = false
        typingIdle?.invalidate()
        typingIdle = nil
        maintenance?.invalidate()
        maintenance = nil
        panelIdle?.invalidate()
        panelIdle = nil
        pendingKeys.removeAll()
        logKeySamples()
        keySamples.removeAll()
        logCommitSamples()
        logFootprint("before-hidden")
        surface.suspendDrawing()
        surface.prepareKeyHaptics(enabled: false)
        logFootprint("hidden-cleared")
        do { try performance.save(in: Self.supportDirectory) }
        catch {
            if let data = try? performance.appearanceReport() {
                os_log("Keyboard performance report could not be saved, appearance=%{public}@",
                       log: keyboardLog, type: .default, String(decoding: data, as: UTF8.self))
            }
        }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        logFootprint("hidden")
    }

    private func updateHeight() {
        let height = surface.preferredHeight
        guard heightConstraint?.constant != height else { return }
        heightConstraint?.constant = height
        surface.targetHeight = height
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        updateHeight()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let sample = LayoutSample(size: surface.bounds.size, windowSize: view.window?.bounds.size ?? .zero,
                                  direction: surface.isLandscape ? "landscape" : "portrait", targetHeight: surface.targetHeight)
        guard sample != lastLayout else { return }
        lastLayout = sample
        os_log("Keyboard layout instance=%{public}@ view_width_pt=%{public}.1f view_height_pt=%{public}.1f window_width_pt=%{public}.1f window_height_pt=%{public}.1f target_height_pt=%{public}.1f orientation=%{public}@",
               log: keyboardLog, type: .default, instance, Double(sample.size.width), Double(sample.size.height),
               Double(sample.windowSize.width), Double(sample.windowSize.height), Double(sample.targetHeight), sample.direction)
    }

    override func viewWillTransition(to size: CGSize, with coordinator: UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size, with: coordinator)
        rotationPending = visible
        surface.transitioning = true
        if !coordinator.animate(alongsideTransition: nil, completion: { [weak self] _ in
            self?.updateHeight()
            self?.surface.transitioning = false
        }) {
            updateHeight()
            surface.transitioning = false
        }
    }

    override func textWillChange(_ textInput: (any UITextInput)?) {
        super.textWillChange(textInput)
        checkHostChange()
    }

    override func textDidChange(_ textInput: (any UITextInput)?) {
        super.textDidChange(textInput)
        guard visible, isViewLoaded, !applyingHostEdits else { return }
        hostLifecycleReady = true
        refreshHost()
        render()
    }

    override func selectionDidChange(_ textInput: (any UITextInput)?) {
        super.selectionDidChange(textInput)
        if checkHostChange() { render() }
    }

    @objc private func trackInputModeKey(_ button: UIButton, with event: UIEvent) {
        if let touch = event.touches(for: button)?.first(where: { $0.phase == .began }) {
            surface.globeTouchDown(at: touch.timestamp)
        }
        handleInputModeList(from: button, with: event)
    }

    private func tap(_ key: KeyboardKey, at time: TimeInterval, repeating: Bool, heldShift: Bool) {
        guard visible else { return }
        cancelPrediction()
        let started = ProcessInfo.processInfo.systemUptime
        performance.recordKey()
        let first = !reportedFirstPress
        reportedFirstPress = true
        if case .letter = key { letterCount += 1 }
        let action = state.tap(key, at: time, repeating: repeating, heldShift: heldShift)
        keyNumber += 1
        pendingKeys.append(KeyDraw(number: keyNumber, started: started, first: first, measured: action != nil))
        if let action {
            let commit = CommitMethod(key).map { CommitEvent(method: $0, started: time) }
            send(action, key: (keyNumber, time), commit: commit)
        }
        else { render() }
        if reportedTypingFootprint { scheduleTypingIdle() }
    }

    private func bar(_ action: BarAction) {
        guard visible else { return }
        cancelPrediction()
        checkHostChange()
        guard let typing = input.typing, let proxy = connectedProxy else { return }
        switch action {
        case .expand:
            if overlay == .candidates {
                withHost(proxy) { _ = typing.goToPage(0, host: $0) }
                closeCandidates()
            } else {
                logFootprint("before-expanded")
                overlay = .candidates
                resetCandidatePages(typing.composition)
                surface.resetTouches()
            }
        case .filter(let language):
            guard overlay == .candidates, expandedPages.first?.forcedLanguage != language else { return }
            withHost(proxy) { host in
                _ = typing.goToPage(0, host: host)
                input.send(.filter(language), to: host)
            }
            resetCandidatePages(typing.composition)
        }
        render()
    }

    private func resetCandidatePages(_ composition: Composition?) {
        expandedRevision += 1
        expandedPages = composition.map { [$0] } ?? []
        hasMoreCandidates = composition?.page.hasNext == true
    }

    private func closeCandidates() {
        overlay = .keys
        resetCandidatePages(nil)
    }

    private func loadMoreCandidates() {
        checkHostChange()
        guard overlay == .candidates, hasMoreCandidates, let typing = input.typing,
              let proxy = connectedProxy, let page = expandedPages.last?.page.index else { return }
        withHost(proxy) { host in
            if typing.goToPage(page + 1, host: host), let next = typing.composition {
                expandedPages.append(next)
                hasMoreCandidates = next.page.hasNext
            } else {
                hasMoreCandidates = false
            }
        }
        render()
    }

    private func selectCandidate(_ index: Int, at time: TimeInterval) {
        let commit = CommitEvent(method: .candidate, started: time)
        if overlay == .keys { send(.select(index), commit: commit); return }
        cancelPrediction()
        checkHostChange()
        guard overlay == .candidates, let typing = input.typing, let proxy = connectedProxy else { return }
        var item = index
        for page in expandedPages {
            if page.candidates.indices.contains(item) {
                let host = withHost(proxy, measureCommit: true) { host in
                    if typing.goToPage(page.page.index, host: host),
                       let candidates = typing.composition?.candidates, candidates.indices.contains(item),
                       candidates[item] == page.candidates[item] {
                        input.send(.select(item), to: host, deferPrediction: true)
                    }
                    if host.edited, typing.composition?.commit.isEmpty == false {
                        closeCandidates()
                    } else {
                        _ = typing.goToPage(0, host: host)
                        resetCandidatePages(typing.composition)
                    }
                }
                renderAfterInput(commit: commit, host: host)
                scheduleMaintenance()
                return
            }
            item -= page.candidates.count
        }
    }

    private func send(_ action: InputAction, key: (number: Int, time: TimeInterval)? = nil, commit: CommitEvent? = nil) {
        guard visible, Self.sharedTyping.owns(input) else { return }
        checkHostChange()
        var host: ProxyHost?
        if let proxy = connectedProxy {
            let deferReading = key.map {
                readingCadence.shouldDefer(keyAt: $0.time, alreadyQueued: readingUpdate != nil)
            } ?? false
            host = withHost(proxy, key: key, measureCommit: commit != nil) {
                input.send(action, to: $0, deferReading: deferReading, deferPrediction: true)
            }
            if let key, let index = pendingKeys.indices.last, pendingKeys[index].number == key.number {
                pendingKeys[index].engineTime = input.typing?.lastEngineKeyTime
            }
        } else if input.typing == nil {
            input.send(action, to: ProxyHost(nil))
        }
        renderAfterInput(commit: commit, host: host)
        if input.typing?.hasPendingReading != true { cancelReadingUpdate() }
        else if let key { scheduleReadingUpdate(key: key) }
        scheduleMaintenance()
    }

    private func renderAfterInput(commit: CommitEvent?, host: ProxyHost?) {
        guard let commit, let typing = input.typing, typing.didCommit,
              let host, let hostAt = host.commitReturnedAt else { render(); return }
        var sample = CommitSample(event: commit, hostAt: hostAt, insertAt: host.insertReturnedAt,
                                  engine: typing.lastEngineKeyTime ?? 0, learning: typing.lastLearningTime,
                                  insert: host.insertTime, mark: host.markTime + host.unmarkTime)
        sample.barTime = drawCommitBar()
        if typing.hasPendingPrediction {
            pendingCommit = sample
            let target = PredictionFrameTarget(self)
            let link = CADisplayLink(target: target, selector: #selector(PredictionFrameTarget.tick(_:)))
            predictionFrame = link
            link.add(to: .main, forMode: .common)
        } else {
            logCommit(sample, prediction: "none")
        }
    }

    private func drawCommitBar() -> TimeInterval? {
        commitBarTime = nil
        drawingCommit = true
        render()
        drawingCommit = false
        return commitBarTime
    }

    fileprivate func publishPrediction(on frame: CADisplayLink) {
        guard predictionFrame === frame else { return }
        frame.invalidate()
        predictionFrame = nil
        checkHostChange()
        guard var sample = pendingCommit, let typing = input.typing, connectedProxy != nil else {
            cancelPrediction()
            return
        }
        pendingCommit = nil
        sample.prediction = typing.publishPendingPrediction() ?? 0
        let available = typing.composition?.isPredicting == true
        if available, let duration = drawCommitBar() {
            sample.barTime = (sample.barTime ?? 0) + duration
            sample.predictionDrawnAt = ProcessInfo.processInfo.systemUptime
        }
        logCommit(sample, prediction: available ? "available" : "empty")
    }

    private func cancelPrediction() {
        predictionFrame?.invalidate()
        predictionFrame = nil
        input.typing?.discardPendingPrediction()
        if let sample = pendingCommit {
            pendingCommit = nil
            logCommit(sample, prediction: "cancelled")
        }
    }

    private func scheduleReadingUpdate(key: (number: Int, time: TimeInterval)) {
        readingKey = key
        // One bounded window per burst. New keys replace the pending reading
        // without moving the deadline or allocating more work on the main run loop.
        guard readingUpdate == nil else { return }
        let timer = Timer(timeInterval: ReadingCadence.frameInterval, repeats: false) { [weak self] _ in
            guard let self else { return }
            let key = self.readingKey
            self.cancelReadingUpdate()
            self.checkHostChange()
            guard let typing = self.input.typing, typing.hasPendingReading,
                  let proxy = self.connectedProxy else { return }
            self.withHost(proxy, key: key, coalesced: true) { typing.flushPendingReading(to: $0) }
        }
        readingUpdate = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    private func cancelReadingUpdate() {
        readingUpdate?.invalidate()
        readingUpdate = nil
        readingKey = nil
    }

    private func scheduleMaintenance() {
        maintenance?.invalidate()
        if input.typing?.composition?.isActive != true {
            maintenance = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: false) { [weak self] _ in
                guard let self, self.visible, self.input.typing?.composition?.isActive != true else { return }
                self.input.typing?.pollMemory(maintain: true)
                self.render()
            }
        }
    }

    @discardableResult
    private func withHost(_ proxy: UITextDocumentProxy, key: (number: Int, time: TimeInterval)? = nil, coalesced: Bool = false,
                          measureCommit: Bool = false, _ body: (ProxyHost) -> Void) -> ProxyHost {
        let before = documentPosition(proxy)
        let uptime = ProcessInfo.processInfo.systemUptime
        let initial = pendingEdit(at: uptime) ?? before
        let host = ProxyHost(proxy, expected: initial, markedStart: markedStart, measureCommit: measureCommit)
        applyingHostEdits = true
        body(host)
        applyingHostEdits = false
        if visible, let returned = host.markReturnedAt {
            readingCadence.didWrite(returnedAt: returned)
            performance.recordMark(duration: host.markTime, keyAt: key?.time, returnedAt: returned)
        }
        if let key, host.markCalls > 0 {
            os_log("Keyboard host key=%{public}d set_marked_text_ms=%{public}.2f calls=%{public}d coalesced=%{public}d instance=%{public}@",
                   log: keyboardLog, type: .info, key.number, host.markTime * 1000, host.markCalls,
                   coalesced ? 1 : 0, instance)
        }
        markedStart = host.markedStart
        if host.edited { markedEnd = markedStart == nil ? nil : host.expected }
        if host.edited, let expected = host.expected {
            let current = documentPosition(proxy)
            let original = expectedEdit?.original ?? before
            if !expected.matchesOwnEdit(current), host.markedStart?.inserting("").matchesOwnEdit(current) != true,
               expected.isAwaitingOwnEdit(from: before, observed: current)
                || expected.isAwaitingOwnEdit(from: initial, observed: current) {
                expectedEdit = (original, expected, uptime + 0.4)
            } else {
                expectedEdit = nil
            }
            remember(proxy, at: current)
        } else {
            remember(proxy, at: before)
        }
        return host
    }

    private func pendingEdit(at time: TimeInterval) -> DocumentPosition? {
        guard let expectedEdit else { return nil }
        if expectedEdit.expiry >= time { return expectedEdit.position }
        self.expectedEdit = nil
        return nil
    }

    private var connectedProxy: UITextDocumentProxy? {
        guard visible, hostLifecycleReady, Self.sharedTyping.owns(input) else { return nil }
        return value(forKey: #keyPath(UIInputViewController.textDocumentProxy)) as? UITextDocumentProxy
    }

    private func refreshHost() {
        guard let proxy = connectedProxy else { hostDark = nil; return }
        checkHostChange()
        // The appearance or text callback can precede the actual remote document.
        let connected = position?.document != nil
        surface.hasGlobe = connected && needsInputModeSwitchKey
        switch connected ? proxy.keyboardAppearance : nil {
        case .dark: hostDark = true
        case .light: hostDark = false
        default: hostDark = nil
        }
        surface.returnTitle = returnLabel(connected ? proxy.returnKeyType : nil)
        if input.typing == nil, Self.sharedTyping.readyAt != nil {
            withHost(proxy) { host in
                Self.sharedTyping.attach(input, host: host) { typing in
                    typing.prepareAppearance { source in
                        os_log("settings source=%{public}@", log: keyboardLog, type: .default, source.rawValue)
                    } cleared: { request in
                        os_log("clear-memory handled request=%{public}@", log: keyboardLog, type: .default,
                               request.uuidString)
                    }
                }
            }
        }
        if connected, let typing = input.typing, !reportedLearningStorage {
            reportedLearningStorage = true
            os_log("Learning storage writable=%{public}d attached=%{public}d full_access=%{public}d",
                   log: keyboardLog, type: .default, typing.containerWritable == true ? 1 : 0,
                   typing.memoryAttached ? 1 : 0, hasFullAccess ? 1 : 0)
        }
    }

    private func documentPosition(_ proxy: UITextDocumentProxy) -> DocumentPosition {
        DocumentPosition(document: documentID(proxy), before: proxy.documentContextBeforeInput,
                         after: proxy.documentContextAfterInput, selection: proxy.selectedText)
    }

    // The public Objective-C getter can return nil before Swift's non-optional UUID bridge is safe.
    private func documentID(_ proxy: UITextDocumentProxy) -> UUID? {
        guard let object = proxy as? NSObject, object.responds(to: #selector(getter: UITextDocumentProxy.documentIdentifier))
        else { return nil }
        return object.value(forKey: #keyPath(UITextDocumentProxy.documentIdentifier)) as? UUID
    }

    private func remember(_ proxy: UITextDocumentProxy, at current: DocumentPosition) {
        position = current
        previousProxy = proxy
    }

    @discardableResult
    private func checkHostChange() -> Bool {
        guard !applyingHostEdits, let proxy = connectedProxy else { return false }
        let current = documentPosition(proxy)
        let sameProxy = previousProxy === proxy
        if (current.document != nil || sameProxy),
           markedStart?.inserting("").matchesOwnEdit(current) == true
            || markedEnd?.matchesOwnEdit(current) == true {
            remember(proxy, at: current)
            return false
        }
        if let expected = pendingEdit(at: ProcessInfo.processInfo.systemUptime), let pending = expectedEdit,
           current.document != nil || sameProxy {
            if expected.matchesOwnEdit(current) {
                expectedEdit = nil
                remember(proxy, at: current)
                return true
            }
            if let position, expected.isAwaitingOwnEdit(from: position, observed: current)
                || expected.isAwaitingOwnEdit(from: pending.original, observed: current) {
                remember(proxy, at: current)
                return false
            }
        }
        guard let position else {
            remember(proxy, at: current)
            return true
        }
        if position == current, current.document != nil || sameProxy {
            remember(proxy, at: current)
            return false
        }

        if position.document == current.document, current.document != nil || sameProxy {
            finishForHostChange(proxy)
        } else if let previousProxy, let document = position.document, documentID(previousProxy) == document {
            finishForHostChange(previousProxy)
        } else {
            // There is no usable proxy for the old document. Clear it without leaking text into the new field.
            finishForHostChange(nil)
        }
        remember(proxy, at: documentPosition(proxy))
        return true
    }

    private func finishForHostChange(_ proxy: UITextDocumentProxy?, preservingPendingReading: Bool = false) {
        cancelPrediction()
        cancelReadingUpdate()
        expectedEdit = nil
        if let proxy, let current = connectedProxy, proxy === current {
            withHost(proxy) { input.finish(host: $0, preservingPendingReading: preservingPendingReading) }
        } else {
            applyingHostEdits = true
            input.finish(host: ProxyHost(proxy), preservingPendingReading: false)
            applyingHostEdits = false
        }
        markedStart = nil
        markedEnd = nil
        readingCadence = ReadingCadence()
        state.resetShift()
        closeCandidates()
        surface.resetTouches()
    }

    private func render() {
        guard visible else { return }
        let typing = input.typing
        let settings = typing?.settings ?? AppPreferences.defaults
        if overlay == .candidates, typing?.composition?.candidates.isEmpty != false { closeCandidates() }
        let composition = expandedPages.first ?? typing?.composition
        surface.overlay = overlay
        surface.expandedItems = expandedPages.flatMap { $0.candidates.map(CandidateItem.init) }
        surface.expandedRevision = expandedRevision
        surface.hasMoreCandidates = hasMoreCandidates
        surface.keyState = state
        surface.english = settings.englishMode || typing?.dictionaryFailed == true
        let before = pendingEdit(at: ProcessInfo.processInfo.systemUptime)?.before ?? position?.before
        surface.comma = typing?.commaTitle(before: before) ?? "，"
        surface.settings = settings
        surface.composition = composition
        appearance.update(systemDark: surface.traitCollection.userInterfaceStyle == .dark, hostDark: hostDark)
        surface.dark = appearance.dark
        if let typing {
            if typing.dictionaryFailed { surface.warning = "词典加载失败 · 英文直输" }
            else if typing.memoryUnsaved { surface.warning = "学习记录没能保存" }
            else if composition?.isCompositionFull == true { surface.warning = "已到长度上限，请先选字" }
            else { surface.warning = nil }
        } else {
            surface.warning = "正在载入词典…"
        }
        surface.reload()
    }

    private func returnLabel(_ type: UIReturnKeyType?) -> String {
        switch type ?? .default {
        case .go: return "前往"
        case .google, .search, .yahoo: return "搜索"
        case .join: return "加入"
        case .next: return "下一项"
        case .route: return "路线"
        case .send: return "发送"
        case .done: return "完成"
        case .emergencyCall: return "紧急呼叫"
        case .continue: return "继续"
        default: return ""
        }
    }

    private func frameDidDraw(_ frame: KeyboardView.Frame, drawn: KeyboardView.Regions,
                              rebuilt: KeyboardView.Regions, barDrawnAt: TimeInterval, barTime: TimeInterval) {
        guard visible else { return }
        let now = ProcessInfo.processInfo.systemUptime
        if drawingCommit { commitBarTime = barTime }
        let previous = lastDrawnFrame
        lastDrawnFrame = frame
        if rebuilt.contains([.area, .bar]) {
            let viewport = frame.viewport
            os_log("Keyboard viewport drawn instance=%{public}@ width_pt=%{public}.1f height_pt=%{public}.1f scale=%{public}.1f",
                   log: keyboardLog, type: .default, instance, Double(viewport.size.width),
                   Double(viewport.size.height), Double(viewport.scale))
        }
        if rotationPending || previous.map({ frame.viewport != $0.viewport }) == true {
            rotationPending = false
            logFootprint("rotated")
        }
        if let previous, frame.dark != previous.dark { logFootprint("appearance") }
        if let typing = input.typing {
            if appearedAt != nil { reportReadyFrame(frame, drawnAt: now) }
            recordKeyDraws(at: barDrawnAt, barTime: barTime, drawn: drawn, rebuilt: rebuilt, typing: typing)
            if letterCount >= 8, !reportedTypingFootprint {
                reportedTypingFootprint = true
                sampleAfterDrawing("eight-letters")
                scheduleTypingIdle()
            }
        }
        if let event = panelEvent(from: previous, to: frame) {
            logFootprint(event)
            panelIdle?.invalidate()
            panelIdle = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in
                guard let self, self.visible, self.surface.isDisplaying(frame) else { return }
                self.logFootprint(event + "-idle")
            }
        }
    }

    private func panelEvent(from previous: KeyboardView.Frame?, to frame: KeyboardView.Frame) -> String? {
        let previousOverlay = previous?.overlay ?? .keys
        if previousOverlay != frame.overlay {
            return frame.overlay == .candidates ? "expanded" : "expanded-closed"
        }
        if (previous?.panel ?? .letters) != frame.panel {
            switch frame.panel {
            case .letters: return "numbers-closed"
            case .numbers: return "numbers"
            case .symbols: return "symbols"
            }
        }
        return nil
    }

    private func reportReadyFrame(_ frame: KeyboardView.Frame, drawnAt: TimeInterval) {
        let number = appearanceNumber
        DispatchQueue.main.async { [weak self] in
            guard let self, self.visible, self.appearanceNumber == number, self.surface.isDisplaying(frame),
                  let appearedAt = self.appearedAt, let readyAt = Self.sharedTyping.readyAt
            else { return }
            self.appearedAt = nil
            let size = frame.viewport.size
            os_log("Keyboard ready frame instance=%{public}@ appearance_to_ready_ms=%{public}.2f ready_before_appearance=%{public}d width_pt=%{public}.1f height_pt=%{public}.1f",
                   log: keyboardLog, type: .default, self.instance, (drawnAt - appearedAt) * 1000,
                   readyAt <= appearedAt ? 1 : 0, Double(size.width), Double(size.height))
            self.logFootprint("engine-ready")
        }
    }

    private func recordKeyDraws(at time: TimeInterval, barTime: TimeInterval, drawn: KeyboardView.Regions,
                                rebuilt: KeyboardView.Regions, typing: Typing) {
        for key in pendingKeys {
            let elapsed = (time - key.started) * 1000
            performance.recordDraw(milliseconds: elapsed)
            if key.measured {
                os_log("Keyboard key=%{public}d key_to_draw_ms=%{public}.2f engine_ms=%{public}.2f candidate_draw_ms=%{public}.2f instance=%{public}@",
                       log: keyboardLog, type: .info, key.number, elapsed,
                       key.engineTime.map { $0 * 1000 } ?? -1, barTime * 1000, instance)
            }
            if key.first {
                os_log("Candidate bar first_key_to_draw_ms=%{public}.2f instance=%{public}@",
                       log: keyboardLog, type: .default, elapsed, instance)
            } else if key.measured, !typing.dictionaryFailed {
                keySamples.append(elapsed)
                if keySamples.count == 32 { logKeySamples() }
            }
            if elapsed > KeyboardPerformance.slowKeyMilliseconds {
                let composition = surface.composition
                let length = (composition?.selected.count ?? 0) + (composition?.remaining.count ?? 0)
                os_log("Keyboard slow key key_to_draw_ms=%{public}.2f instance=%{public}@ drawn=%{public}@ rebuilt=%{public}@ candidate_count=%{public}d composition_length=%{public}d",
                       log: keyboardLog, type: .default, elapsed, instance, drawn.names, rebuilt.names,
                       composition?.candidates.count ?? 0, length)
            }
        }
        pendingKeys.removeAll(keepingCapacity: true)
    }

    private func logKeySamples() {
        guard !keySamples.isEmpty else { return }
        keySamples.sort()
        let count = keySamples.count
        os_log("Candidate bar key_to_draw_ms p50=%{public}.2f p95=%{public}.2f max=%{public}.2f n=%{public}d instance=%{public}@",
               log: keyboardLog, type: .default, keySamples[(count - 1) / 2],
               keySamples[Int(ceil(Double(count) * 0.95)) - 1], keySamples[count - 1], count, instance)
        keySamples.removeAll(keepingCapacity: true)
    }

    private func logCommit(_ sample: CommitSample, prediction: String) {
        let elapsed = max(0, sample.hostAt - sample.event.started) * 1000
        let toInsert = sample.insertAt.map { max(0, $0 - sample.event.started) * 1000 } ?? -1
        let toPrediction = sample.predictionDrawnAt.map { max(0, $0 - sample.event.started) * 1000 } ?? -1
        let slow = elapsed > 16 || sample.learning > 0.016 || sample.prediction > 0.016
            || (sample.barTime ?? 0) > 0.016
        os_log("Keyboard %{public}@ method=%{public}@ event_to_host_ms=%{public}.3f event_to_insert_ms=%{public}.3f engine_ms=%{public}.3f learning_ms=%{public}.3f insert_ms=%{public}.3f marked_ms=%{public}.3f prediction_ms=%{public}.3f candidate_draw_ms=%{public}.3f prediction_ready_ms=%{public}.3f prediction=%{public}@ instance=%{public}@",
               log: keyboardLog, type: slow ? .default : .info, slow ? "slow commit" : "commit",
               sample.event.method.rawValue, elapsed, toInsert, sample.engine * 1000, sample.learning * 1000,
               sample.insert * 1000, sample.mark * 1000, sample.prediction * 1000,
               sample.barTime.map { $0 * 1000 } ?? -1, toPrediction, prediction, instance)
        commitSamples.append(elapsed)
        if commitSamples.count == 32 { logCommitSamples() }
    }

    private func logCommitSamples() {
        guard !commitSamples.isEmpty else { return }
        commitSamples.sort()
        let count = commitSamples.count
        os_log("Keyboard commit event_to_host_ms p50=%{public}.3f p95=%{public}.3f max=%{public}.3f n=%{public}d instance=%{public}@",
               log: keyboardLog, type: .default, commitSamples[(count - 1) / 2],
               commitSamples[Int(ceil(Double(count) * 0.95)) - 1], commitSamples[count - 1], count, instance)
        commitSamples.removeAll(keepingCapacity: true)
    }

    private func sampleAfterDrawing(_ event: String) {
        let number = appearanceNumber
        guard let frame = lastDrawnFrame else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self, self.visible, self.appearanceNumber == number, self.surface.isDisplaying(frame) else { return }
            self.logFootprint(event)
        }
    }

    private func scheduleTypingIdle() {
        typingIdle?.invalidate()
        guard visible else { return }
        typingIdle = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in
            self?.logFootprint("typing-idle")
            self?.logKeySamples()
        }
    }

    private func logFootprint(_ event: String) {
        let usage = surface.layerUsage
        guard let sample = KeyboardDiagnostics.footprint() else {
            os_log("Keyboard memory measurement failed stage=%{public}@ instance=%{public}@ drawing_pixels=%{public}llu layer_count=%{public}llu",
                   log: keyboardLog, type: .error, event, instance, usage.pixels, usage.layers)
            return
        }
        var heap = malloc_statistics_t()
        malloc_zone_statistics(nil, &heap)
        os_log("Keyboard memory stage=%{public}@ instance=%{public}@ phys_footprint_bytes=%{public}llu ledger_phys_footprint_peak_bytes=%{public}lld drawing_pixels=%{public}llu layer_count=%{public}llu malloc_in_use_bytes=%{public}llu malloc_allocated_bytes=%{public}llu",
               log: keyboardLog, type: .default, event, instance, sample.bytes, sample.peakBytes, usage.pixels, usage.layers,
               UInt64(heap.size_in_use), UInt64(heap.size_allocated))
    }
}

@MainActor
private final class PredictionFrameTarget: NSObject {
    weak var controller: KeyboardController?

    init(_ controller: KeyboardController) { self.controller = controller }

    @objc func tick(_ frame: CADisplayLink) {
        if let controller { controller.publishPrediction(on: frame) }
        else { frame.invalidate() }
    }
}

private final class ProxyHost: InputHost {
    let proxy: UITextDocumentProxy?
    private(set) var expected: DocumentPosition?
    private(set) var edited = false
    private(set) var markedStart: DocumentPosition?
    private(set) var markTime: TimeInterval = 0
    private(set) var markCalls = 0
    private(set) var markReturnedAt: TimeInterval?
    private(set) var insertTime: TimeInterval = 0
    private(set) var unmarkTime: TimeInterval = 0
    private(set) var insertReturnedAt: TimeInterval?
    private(set) var commitReturnedAt: TimeInterval?
    private let measureCommit: Bool

    init(_ proxy: UITextDocumentProxy?, expected: DocumentPosition? = nil, markedStart: DocumentPosition? = nil,
         measureCommit: Bool = false) {
        self.proxy = proxy
        self.expected = expected
        self.markedStart = markedStart
        self.measureCommit = measureCommit
    }

    var beforeInput: String? {
        if let markedStart { return markedStart.before }
        if let expected { return expected.before }
        return proxy?.documentContextBeforeInput
    }

    var hasSelection: Bool {
        if markedStart != nil { return false }
        if let expected { return expected.selection != nil }
        return proxy?.selectedText?.isEmpty == false
    }

    func insertText(_ text: String) {
        expected = expected?.inserting(text)
        edited = true
        guard let proxy else { return }
        if measureCommit {
            let started = ProcessInfo.processInfo.systemUptime
            proxy.insertText(text)
            let finished = ProcessInfo.processInfo.systemUptime
            insertTime += finished - started
            insertReturnedAt = finished
            commitReturnedAt = finished
        } else {
            proxy.insertText(text)
        }
    }

    func setMarkedText(_ text: String, selectedRange: NSRange) {
        if markedStart == nil { markedStart = expected }
        expected = markedStart?.inserting(text)
        edited = true
        guard let proxy else { return }
        let started = ProcessInfo.processInfo.systemUptime
        proxy.setMarkedText(text, selectedRange: selectedRange)
        let finished = ProcessInfo.processInfo.systemUptime
        markTime += finished - started
        markReturnedAt = finished
        markCalls += 1
    }

    func unmarkText() {
        markedStart = nil
        edited = true
        guard let proxy else { return }
        if measureCommit {
            let started = ProcessInfo.processInfo.systemUptime
            proxy.unmarkText()
            let finished = ProcessInfo.processInfo.systemUptime
            unmarkTime += finished - started
            commitReturnedAt = finished
        } else {
            proxy.unmarkText()
        }
    }

    func deleteBackward() {
        expected = expected?.deletingBackward()
        edited = true
        proxy?.deleteBackward()
    }
}
