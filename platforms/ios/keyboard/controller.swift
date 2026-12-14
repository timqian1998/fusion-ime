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
    private var intermediateEdits: [DocumentPosition] = []
    private var applyingHostEdits = false
    private lazy var writes = DocumentWriteGate(schedule: { work in DispatchQueue.main.async(execute: work) },
                                               currentDocument: { [weak self] in
        guard let self, let proxy = self.connectedProxy else { return nil }
        return self.writeDocument(proxy)
    })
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
    private var cursor = CursorSlide()
    private var cursorTimer: Timer?
    private var keysAfterCursor: [() -> Void] = []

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
        cursorTimer?.invalidate()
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
        surface.canBeginCursor = { [weak self] in
            guard let self, let typing = self.input.typing else { return false }
            return typing.composition?.isActive != true && self.connectedProxy != nil && !self.cursor.isWaiting
        }
        surface.onCursorBegan = { [weak self] x, time in self?.beginCursor(at: x, time: time) }
        surface.onCursorMoved = { [weak self] x, time in self?.moveCursor(to: x, time: time) }
        surface.onCursorEnded = { [weak self] cancelled in self?.endCursor(cancelled: cancelled) }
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
        intermediateEdits.removeAll(keepingCapacity: true)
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

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        logFootprint("memory-warning")
        surface.releaseCaches()
        logFootprint("memory-warning-cleared")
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
        if cursor.isWaiting {
            keysAfterCursor.append { [weak self] in
                self?.cancelPrediction()
                self?.send(action, key: key, commit: commit)
            }
            render()
            return
        }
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
        guard let commit, let typing = input.typing, typing.didCommit, let host else { render(); return }
        let barTime = drawCommitBar()
        let engineTime = typing.lastEngineKeyTime ?? 0
        let learningTime = typing.lastLearningTime
        let predicting = typing.hasPendingPrediction
        if predicting {
            let target = PredictionFrameTarget(self)
            let link = CADisplayLink(target: target, selector: #selector(PredictionFrameTarget.tick(_:)))
            predictionFrame = link
            link.add(to: .main, forMode: .common)
        }
        let frame = predicting ? predictionFrame : nil
        host.reportCommit { [weak self] host in
            guard let self, let hostAt = host.commitReturnedAt else { return }
            var sample = CommitSample(event: commit, hostAt: hostAt, insertAt: host.insertReturnedAt,
                                      engine: engineTime, learning: learningTime,
                                      insert: host.insertTime, mark: host.markTime + host.unmarkTime)
            sample.barTime = barTime
            if let frame, self.predictionFrame === frame {
                self.pendingCommit = sample
            } else {
                self.logCommit(sample, prediction: predicting ? "cancelled" : "none")
            }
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
        guard let typing = input.typing, connectedProxy != nil else {
            cancelPrediction()
            return
        }
        var sample = pendingCommit
        pendingCommit = nil
        let elapsed = typing.publishPendingPrediction()
        sample?.prediction = elapsed ?? 0
        let available = typing.composition?.isPredicting == true
        if available, let duration = drawCommitBar() {
            let barTime = sample?.barTime ?? 0
            sample?.barTime = barTime + duration
            sample?.predictionDrawnAt = ProcessInfo.processInfo.systemUptime
        }
        if let sample { logCommit(sample, prediction: available ? "available" : "empty") }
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
        let host = makeHost(proxy, expected: initial, measureCommit: measureCommit) { [weak self] duration, returned in
            guard let self, self.visible else { return }
            self.readingCadence.didWrite(returnedAt: returned)
            self.performance.recordMark(duration: duration, keyAt: key?.time, returnedAt: returned)
            if let key {
                os_log("Keyboard host key=%{public}d set_marked_text_ms=%{public}.2f calls=1 coalesced=%{public}d instance=%{public}@",
                       log: keyboardLog, type: .info, key.number, duration * 1000, coalesced ? 1 : 0, self.instance)
            }
        }
        applyingHostEdits = true
        body(host)
        applyingHostEdits = false
        markedStart = host.markedStart
        if host.edited { markedEnd = markedStart == nil ? nil : host.expected }
        if host.edited, let expected = host.expected {
            let current = documentPosition(proxy)
            let original = expectedEdit?.original ?? before
            if !expected.matchesOwnEdit(current), host.markedStart?.inserting("").matchesOwnEdit(current) != true,
               host.wasQueued || expected.isAwaitingOwnEdit(from: before, observed: current)
                || expected.isAwaitingOwnEdit(from: initial, observed: current) {
                if initial != expected, intermediateEdits.last != initial {
                    if intermediateEdits.count == 16 { intermediateEdits.removeFirst() }
                    intermediateEdits.append(initial)
                }
                expectedEdit = (original, expected, uptime + 0.4)
            } else {
                expectedEdit = nil
                intermediateEdits.removeAll(keepingCapacity: true)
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
        intermediateEdits.removeAll(keepingCapacity: true)
        return nil
    }

    private func writeDocument(_ proxy: UITextDocumentProxy, at position: DocumentPosition? = nil) -> DocumentWriteGate.Document {
        let id = position.map(\.document) ?? documentID(proxy)
        if let id { return .identified(id) }
        return .proxy(ObjectIdentifier(proxy))
    }

    private func makeHost(_ proxy: UITextDocumentProxy, expected: DocumentPosition? = nil,
                          measureCommit: Bool = false,
                          markWritten: ((TimeInterval, TimeInterval) -> Void)? = nil) -> ProxyHost {
        let target = writeDocument(proxy, at: expected)
        return ProxyHost(proxy, expected: expected, markedStart: markedStart, measureCommit: measureCommit,
                         markWritten: markWritten) { [weak self] kind, write in
            guard let self else { return false }
            return self.writes.submit(kind, to: target) { [weak self] in
                guard let self else { return }
                let wasApplying = self.applyingHostEdits
                self.applyingHostEdits = true
                write()
                self.applyingHostEdits = wasApplying
            }
        }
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

    private func beginCursor(at x: CGFloat, time: TimeInterval) {
        checkHostChange()
        guard surface.isSlidingCursor, let proxy = connectedProxy else { return }
        cancelPrediction()
        cancelReadingUpdate()
        withHost(proxy) { input.finish(host: $0) }
        closeCandidates()
        expectedEdit = nil
        intermediateEdits.removeAll(keepingCapacity: true)
        cursor.start(document: writeDocument(proxy), position: documentPosition(proxy), x: x, at: time)
        render()
    }

    private func moveCursor(to x: CGFloat, time: TimeInterval) {
        guard cursor.isSliding, let proxy = connectedProxy else { return }
        guard cursor.document == writeDocument(proxy) else { checkHostChange(); return }
        moveCaret(by: cursor.moved(to: x, at: time), in: proxy)
    }

    private func endCursor(cancelled: Bool) {
        guard cursor.isSliding else { return }
        cursor.release(cancelled: cancelled)
        guard let proxy = connectedProxy else { return }
        guard cursor.document == writeDocument(proxy) else { checkHostChange(); return }
        if !cursor.isWaiting { finishCursor(proxy, at: documentPosition(proxy)) }
        render()
    }

    private func moveCaret(by offset: Int, in proxy: UITextDocumentProxy) {
        if offset != 0 { makeHost(proxy).moveCursor(by: offset) }
        guard cursor.isWaiting else { stopCursorTimer(); return }
        guard cursorTimer == nil else { return }
        // Callbacks can be missing or come before the host's new context does, so keep looking.
        let timer = Timer(timeInterval: 0.015, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.checkHostChange()
            if !self.cursor.isSliding, !self.cursor.isWaiting { self.render() }
        }
        cursorTimer = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    private func stopCursorTimer() {
        cursorTimer?.invalidate()
        cursorTimer = nil
    }

    private func finishCursor(_ proxy: UITextDocumentProxy, at current: DocumentPosition) {
        stopCursorTimer()
        let original = position ?? current
        remember(proxy, at: current)
        if let expected = cursor.position, expected != current {
            expectedEdit = (original, expected, ProcessInfo.processInfo.systemUptime + 0.4)
        }
        let queued = keysAfterCursor
        keysAfterCursor.removeAll(keepingCapacity: true)
        for sendKey in queued { sendKey() }
    }

    private func discardCursor() {
        cursor = CursorSlide()
        stopCursorTimer()
        keysAfterCursor.removeAll(keepingCapacity: true)
    }

    @discardableResult
    private func checkHostChange() -> Bool {
        guard !applyingHostEdits, let proxy = connectedProxy else { return false }
        let current = documentPosition(proxy)
        let target = writeDocument(proxy, at: current)
        writes.discardIfChanged(to: target)
        if cursor.ownsCallbacks(from: target) {
            moveCaret(by: cursor.observe(current, at: ProcessInfo.processInfo.systemUptime), in: proxy)
            if cursor.ownsCallbacks(from: target) { remember(proxy, at: current) }
            else { finishCursor(proxy, at: current) }
            return true
        }
        if let old = cursor.document, old != target { discardCursor() }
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
                intermediateEdits.removeAll(keepingCapacity: true)
                remember(proxy, at: current)
                return true
            }
            if let position, expected.isAwaitingOwnEdit(from: position, observed: current)
                || expected.isAwaitingOwnEdit(from: pending.original, observed: current)
                || intermediateEdits.contains(where: { $0.matchesOwnEdit(current) }) {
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
        discardCursor()
        cancelPrediction()
        cancelReadingUpdate()
        expectedEdit = nil
        intermediateEdits.removeAll(keepingCapacity: true)
        if let proxy, let current = connectedProxy, proxy === current {
            withHost(proxy) { input.finish(host: $0, preservingPendingReading: preservingPendingReading) }
        } else {
            applyingHostEdits = true
            let host = proxy.map { makeHost($0) } ?? ProxyHost(nil)
            input.finish(host: host, preservingPendingReading: false)
            applyingHostEdits = false
        }
        writes.finish(for: proxy.map { writeDocument($0) })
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
        // During a composition the host's text before the caret includes the reading.
        let before = (markedStart ?? pendingEdit(at: ProcessInfo.processInfo.systemUptime) ?? position)?.before
        surface.comma = typing?.commaTitle(before: before) ?? "，"
        surface.punctuationTitles = typing?.punctuationTitles(on: state.panel, before: before) ?? [:]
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
    private(set) var wasQueued = false
    private(set) var markedStart: DocumentPosition?
    private(set) var markTime: TimeInterval = 0
    private(set) var insertTime: TimeInterval = 0
    private(set) var unmarkTime: TimeInterval = 0
    private(set) var insertReturnedAt: TimeInterval?
    private(set) var commitReturnedAt: TimeInterval?
    private let measureCommit: Bool
    private let markWritten: ((TimeInterval, TimeInterval) -> Void)?
    private let submit: ((DocumentWriteGate.Kind, @escaping () -> Void) -> Bool)?
    private var commitWritten: ((ProxyHost) -> Void)?

    init(_ proxy: UITextDocumentProxy?, expected: DocumentPosition? = nil, markedStart: DocumentPosition? = nil,
         measureCommit: Bool = false, markWritten: ((TimeInterval, TimeInterval) -> Void)? = nil,
         submit: ((DocumentWriteGate.Kind, @escaping () -> Void) -> Bool)? = nil) {
        self.proxy = proxy
        self.expected = expected
        self.markedStart = markedStart
        self.measureCommit = measureCommit
        self.markWritten = markWritten
        self.submit = submit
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
        write(.insert) { [self] proxy in
            let started = measureCommit ? ProcessInfo.processInfo.systemUptime : 0
            proxy.insertText(text)
            if measureCommit {
                let finished = ProcessInfo.processInfo.systemUptime
                insertTime += finished - started
                insertReturnedAt = finished
                didWriteCommit(at: finished)
            }
        }
    }

    func setMarkedText(_ text: String, selectedRange: NSRange) {
        if markedStart == nil { markedStart = expected }
        expected = markedStart?.inserting(text)
        write(.mark) { [self] proxy in
            let started = ProcessInfo.processInfo.systemUptime
            proxy.setMarkedText(text, selectedRange: selectedRange)
            let finished = ProcessInfo.processInfo.systemUptime
            let duration = finished - started
            markTime += duration
            markWritten?(duration, finished)
        }
    }

    func unmarkText() {
        markedStart = nil
        write(.unmark) { [self] proxy in
            let started = measureCommit ? ProcessInfo.processInfo.systemUptime : 0
            proxy.unmarkText()
            if measureCommit {
                let finished = ProcessInfo.processInfo.systemUptime
                unmarkTime += finished - started
                didWriteCommit(at: finished)
            }
        }
    }

    func deleteBackward() {
        expected = expected?.deletingBackward()
        write(.delete) { $0.deleteBackward() }
    }

    func moveCursor(by offset: Int) {
        write(.move) { $0.adjustTextPosition(byCharacterOffset: offset) }
    }

    private func write(_ kind: DocumentWriteGate.Kind, _ operation: @escaping (UITextDocumentProxy) -> Void) {
        edited = true
        guard let proxy, let submit else { return }
        if submit(kind, { operation(proxy) }) { wasQueued = true }
    }

    func reportCommit(_ report: @escaping (ProxyHost) -> Void) {
        if commitReturnedAt != nil { report(self) }
        else { commitWritten = report }
    }

    private func didWriteCommit(at time: TimeInterval) {
        commitReturnedAt = time
        let report = commitWritten
        commitWritten = nil
        report?(self)
    }
}
