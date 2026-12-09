#if os(macOS)
import Foundation
import FusionKit
import QuartzCore

extension KeyboardDiagnostics {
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
                            flushAt = eventTime + Typing.markedReadingInterval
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
    }
}
#endif
