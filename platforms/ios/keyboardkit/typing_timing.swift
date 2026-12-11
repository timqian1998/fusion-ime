#if os(macOS)
import Foundation
import FusionKit
import QuartzCore

extension KeyboardDiagnostics {
    private static let baselineReadingInterval: TimeInterval = 0.032

    private final class TimedHost: InputHost {
        let delay: TimeInterval
        var markTime = 0.0
        var marks = 0
        var beforeInput: String? { "" }
        var hasSelection: Bool { false }

        init(delay: TimeInterval) { self.delay = delay }
        func setMarkedText(_ text: String, selectedRange: NSRange) {
            let start = ProcessInfo.processInfo.systemUptime
            if delay > 0 { Thread.sleep(forTimeInterval: delay) }
            markTime += ProcessInfo.processInfo.systemUptime - start
            marks += 1
        }
        func insertText(_ text: String) {}
        func unmarkText() {}
        func deleteBackward() {}
    }

    public static func typingTiming(dictionary: URL) throws {
        var settings = AppPreferences.defaults
        settings.incognito = true
        let typing = Typing(dictionary: dictionary, settings: settings)
        guard !typing.dictionaryFailed else { throw Failure("dictionary unavailable") }
        let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
        let viewport = KeyboardViewport(size: size, hostWidth: size.width, targetHeight: size.height, scale: 3)!
        let layers = KeyboardLayers(viewport: viewport)
        let theme = KeyboardTheme(dark: false)
        let sequences = ["zhongguo", "nihongo", "tsunami", "computer"]
        let warmup = TimedHost(delay: 0)
        for sequence in sequences {
            for key in sequence.unicodeScalars { typing.send(.key(Key(character: key), 0), to: warmup) }
            typing.send(.finish, to: warmup)
        }

        for (delay, deferred) in [(0.0, false), (0.0, true), (0.025, false), (0.025, true)] {
            let host = TimedHost(delay: delay)
            var keyTimes: [Double] = []
            var engineTimes: [Double] = []
            var barTimes: [Double] = []
            for _ in 0..<8 {
                for sequence in sequences {
                    var flushAt: TimeInterval?
                    for (index, key) in sequence.unicodeScalars.enumerated() {
                        // Replay keys 10 ms apart on a synthetic clock. Host writes
                        // at the end of a batch happen between measured frames.
                        let eventTime = Double(index) * 0.010
                        if let deadline = flushAt, eventTime >= deadline {
                            typing.flushPendingReading(to: host)
                            flushAt = nil
                        }
                        autoreleasepool {
                            let started = ProcessInfo.processInfo.systemUptime
                            typing.send(.key(Key(character: key), eventTime), to: host, deferReading: deferred)
                            let barStarted = ProcessInfo.processInfo.systemUptime
                            let items = typing.composition?.candidates.map(CandidateItem.init) ?? []
                            let bar = BarLayout(width: size.width, hasCandidates: !items.isEmpty, overlay: .keys)
                            let strip = CandidateLayout(items: items, width: bar.content.width, theme: theme,
                                                        highlightFirst: typing.composition?.isActive == true)
                            CATransaction.begin()
                            CATransaction.setDisableActions(true)
                            layers.updateBar(bar, expanded: false, warning: nil, theme: theme)
                            layers.updateCandidates(strip, visible: CGRect(origin: .zero, size: bar.content.size),
                                                    expanded: false, theme: theme)
                            CATransaction.commit()
                            let drawn = ProcessInfo.processInfo.systemUptime
                            keyTimes.append(drawn - started)
                            engineTimes.append(typing.lastEngineKeyTime ?? 0)
                            barTimes.append(drawn - barStarted)
                        }
                        if typing.hasPendingReading, flushAt == nil {
                            flushAt = eventTime + baselineReadingInterval
                        }
                    }
                    typing.send(.finish, to: host)
                }
            }
            func summary(_ samples: [Double]) -> String {
                let sorted = samples.sorted()
                return [0.5, 0.95].map {
                    String(format: "%.3f", sorted[Int(ceil(Double(sorted.count) * $0)) - 1] * 1000)
                }.joined(separator: "/")
            }
            let mode = deferred ? "coalesced" : "synchronous"
            print("mode=\(mode) delay_ms=\(Int(delay * 1000)) n=\(keyTimes.count) marks=\(host.marks) "
                  + "key_to_draw_ms=\(summary(keyTimes)) engine_ms=\(summary(engineTimes)) "
                  + "candidate_draw_ms=\(summary(barTimes)) "
                  + String(format: "mean_set_marked_ms=%.3f (timings P50/P95)", host.markTime * 1000 / Double(host.marks)))
        }
        try replayPressLatency(dictionary: dictionary, settings: settings, sequences: sequences)
    }

    private static func replayPressLatency(dictionary: URL, settings: Settings, sequences: [String]) throws {
        let harness = Harness(dictionary: dictionary, settings: settings)
        guard !harness.typing.dictionaryFailed else { throw Failure("dictionary unavailable") }
        let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
        let viewport = KeyboardViewport(size: size, hostWidth: size.width, targetHeight: size.height, scale: 3)!
        let layout = KeyboardLayout(size: size, state: KeyState(), english: false,
                                    globe: false, returnTitle: "", comma: "，")
        let theme = KeyboardTheme(dark: false)
        for sequence in sequences {
            harness.type(sequence)
            harness.reset()
        }

        // Event arrivals and the simulated proxy delay use a virtual clock.
        // The engine and offscreen Core Animation layer work use measured CPU-side times.
        for (spacing, proxyDelay) in [(0.045, 0.003), (0.008, 0.003), (0.008, 0.025)] {
            for baseline in [true, false] {
                let layers = KeyboardLayers(viewport: viewport)
                var presses: [Double] = []
                var writings: [Double] = []
                var marks = 0
                for _ in 0..<8 {
                    for sequence in sequences {
                        harness.reset()
                        var tracker = TouchTracker<Int>()
                        var cadence = ReadingCadence()
                        var clock = 0.0
                        var deadline: TimeInterval?
                        var unwritten: [TimeInterval] = []
                        func measure(_ work: () -> Void) {
                            let start = ProcessInfo.processInfo.systemUptime
                            autoreleasepool(invoking: work)
                            clock += ProcessInfo.processInfo.systemUptime - start
                        }
                        func editHost(_ edit: () -> Void) {
                            let before = harness.host.editCount
                            measure(edit)
                            if harness.host.editCount != before {
                                marks += 1
                                clock += proxyDelay
                                cadence.didWrite(returnedAt: clock)
                                writings.append(contentsOf: unwritten.map { (clock - $0) * 1000 })
                                unwritten.removeAll(keepingCapacity: true)
                            }
                        }
                        func flush(through time: TimeInterval) {
                            guard let due = deadline, due <= time else { return }
                            deadline = nil
                            clock = max(clock, due)
                            editHost { harness.typing.flushPendingReading(to: harness.host) }
                        }
                        func apply(_ effects: [TouchTracker<Int>.Effect]) {
                            for case let .key(.letter(scalar), time, _, _) in effects {
                                let deferred = baseline || cadence.shouldDefer(keyAt: time, alreadyQueued: deadline != nil)
                                unwritten.append(time)
                                editHost { harness.type(scalar, deferReading: deferred) }
                                measure {
                                    let composition = harness.typing.composition
                                    let items = composition?.candidates.map(CandidateItem.init) ?? []
                                    let bar = BarLayout(width: size.width, hasCandidates: !items.isEmpty, overlay: .keys)
                                    let strip = CandidateLayout(items: items, width: bar.content.width, theme: theme,
                                                                highlightFirst: composition?.isActive == true)
                                    CATransaction.begin()
                                    CATransaction.setDisableActions(true)
                                    layers.updateBar(bar, expanded: false, warning: nil, theme: theme)
                                    layers.updateCandidates(strip, visible: CGRect(origin: .zero, size: bar.content.size),
                                                            expanded: false, theme: theme, prefetch: baseline)
                                    CATransaction.commit()
                                }
                                if harness.typing.hasPendingReading, deadline == nil {
                                    deadline = clock + (baseline ? baselineReadingInterval : ReadingCadence.frameInterval)
                                }
                            }
                        }
                        let keys = sequence.unicodeScalars.map(KeyboardKey.letter)
                        for (id, key) in keys.enumerated() {
                            let time = Double(id) * spacing
                            flush(through: time)
                            clock = max(clock, time)
                            let frame = layout.keys.first { $0.key == key }!
                            let point = CGPoint(x: frame.cap.midX, y: frame.cap.midY)
                            let effects = tracker.handle(.began, id: id, point: point, time: time, layout: layout)
                            let feedback = {
                                measure {
                                    CATransaction.begin()
                                    CATransaction.setDisableActions(true)
                                    layers.updatePopup(pressed: frame, layout: layout, choices: [],
                                                       selected: nil, theme: theme)
                                    CATransaction.commit()
                                    if !baseline { CATransaction.flush() }
                                }
                                presses.append((clock - time) * 1000)
                            }
                            if baseline {
                                apply(effects)
                                feedback()
                            } else {
                                TouchTracker<Int>.deliverPress(effects, submitFeedback: feedback, apply: apply)
                            }
                            if id > 0 { _ = tracker.handle(.ended, id: id - 1, point: point, time: time, layout: layout) }
                            if id == keys.count - 1 {
                                let release = time + spacing / 2
                                flush(through: release)
                                clock = max(clock, release)
                                apply(tracker.handle(.ended, id: id, point: point, time: release, layout: layout))
                            }
                        }
                        flush(through: .infinity)
                        guard unwritten.isEmpty, harness.typing.composition?.remaining == sequence,
                              harness.host.marked?.filter({ !$0.isWhitespace }) == sequence else {
                            throw Failure("press replay lost a key or the last host write")
                        }
                    }
                }
                let labels = "mode=\(baseline ? "before" : "after") spacing_ms=\(Int(spacing * 1000)) "
                    + "proxy_delay_ms=\(Int(proxyDelay * 1000)) marks=\(marks)"
                for (label, samples) in [("press_to_popup_ms", presses), ("key_to_marked_text_ms", writings)] {
                    guard let timing = KeyboardPerformance.Timing(samples) else { throw Failure("no press replay samples") }
                    print(String(format: "%@ p50=%.3f p95=%.3f n=%d %@", label, timing.p50, timing.p95, timing.n, labels))
                }
            }
        }
    }
}
#endif
