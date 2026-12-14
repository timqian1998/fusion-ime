import Darwin
import Foundation
import FusionKit
#if os(macOS)
import QuartzCore
#endif

public struct KeyboardPerformance {
    public static let slowKeyMilliseconds = 16.0

    struct Timing: Codable {
        let n: Int
        let p50: Double
        let p95: Double
        let max: Double
        let firstFive: [Double]

        init?(_ samples: [Double]) {
            guard !samples.isEmpty else { return nil }
            let sorted = samples.sorted()
            n = samples.count
            p50 = Self.rounded(sorted[(samples.count - 1) / 2])
            p95 = Self.rounded(sorted[Int(ceil(Double(samples.count) * 0.95)) - 1])
            max = Self.rounded(sorted[samples.count - 1])
            firstFive = samples.prefix(5).map(Self.rounded)
        }

        private static func rounded(_ milliseconds: Double) -> Double {
            (milliseconds * 1000).rounded() / 1000
        }
    }

    struct Summary: Codable {
        let keyCount: Int
        let slowKeys: Int
        let edgeTouchesRecognizersChanged: Int
        let pressToPopupMs: Timing?
        let keyToDrawMs: Timing?
        let setMarkedTextMs: Timing?
        let keyToMarkedTextMs: Timing?
        // Reports saved by 1.0.3 (8) and earlier do not have these.
        let build: Int?
        let peakFootprintBytes: Int64?
    }

    public private(set) var keyCount = 0
    public var edgeTouchesRecognizersChanged = 0
    public var build = (Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String).flatMap { Int($0) }
    private var slowKeys = 0
    private var presses: [Double] = []
    private var draws: [Double] = []
    private var marks: [Double] = []
    private var markLatencies: [Double] = []

    public init() {}

    public mutating func recordKey() { keyCount += 1 }

    public mutating func recordPress(at start: TimeInterval, submittedAt end: TimeInterval) {
        presses.append(max(0, end - start) * 1000)
    }

    public mutating func recordDraw(milliseconds: Double) {
        draws.append(milliseconds)
        if milliseconds > Self.slowKeyMilliseconds { slowKeys += 1 }
    }

    public mutating func recordMark(duration: TimeInterval, keyAt: TimeInterval?, returnedAt: TimeInterval) {
        marks.append(duration * 1000)
        if let keyAt { markLatencies.append(max(0, returnedAt - keyAt) * 1000) }
    }

    public func save(in directory: URL?) throws {
        guard let directory else { throw CocoaError(.fileNoSuchFile) }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let lock = directory.appendingPathComponent("keyboard-perf.lock")
        let descriptor = open(lock.path, O_CREAT | O_WRONLY, S_IRUSR | S_IWUSR)
        guard descriptor >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        defer { close(descriptor) }
        guard flock(descriptor, LOCK_EX) == 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        let file = directory.appendingPathComponent("keyboard-perf.json")
        var reports = try Self.load(from: file)
        reports.append(summary)
        try Self.encode(Array(reports.suffix(20))).write(to: file, options: .atomic)
    }

    public func appearanceReport() throws -> Data { try Self.encode(summary) }

    private var summary: Summary {
        Summary(keyCount: keyCount, slowKeys: slowKeys, edgeTouchesRecognizersChanged: edgeTouchesRecognizersChanged,
                pressToPopupMs: Timing(presses), keyToDrawMs: Timing(draws),
                setMarkedTextMs: Timing(marks), keyToMarkedTextMs: Timing(markLatencies),
                build: build, peakFootprintBytes: KeyboardDiagnostics.footprint()?.peakBytes)
    }

    private static func load(from file: URL) throws -> [Summary] {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        do { return try decoder.decode([Summary].self, from: Data(contentsOf: file)) }
        catch let error as CocoaError where error.code == .fileReadNoSuchFile { return [] }
    }

    private static func encode(_ reports: some Encodable) throws -> Data {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(reports)
    }
}

public enum KeyboardDiagnostics {
    public struct Failure: Error, CustomStringConvertible {
        public let description: String
        public init(_ description: String) { self.description = description }
    }

    public struct Footprint {
        public let bytes: UInt64
        public let peakBytes: Int64
    }

    public static func footprint() -> Footprint? {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.stride)
        let result = withUnsafeMutablePointer(to: &info) { info in
            info.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS,
              let peakOffset = MemoryLayout<task_vm_info_data_t>.offset(of: \.ledger_phys_footprint_peak),
              Int(count) * MemoryLayout<integer_t>.stride >= peakOffset + MemoryLayout<Int64>.size
        else { return nil }
        return Footprint(bytes: info.phys_footprint, peakBytes: info.ledger_phys_footprint_peak)
    }

    public static func run(dictionary: URL) throws {
        let start = ProcessInfo.processInfo.systemUptime
        let baseline = footprint()
        var settings = Settings()
        settings.incognito = true
        settings.predictAfterCommit = true
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let harness = Harness(dictionary: dictionary, settings: settings, directory: directory)
        guard !harness.typing.dictionaryFailed else { throw Failure("dictionary unavailable") }
        let ready = ProcessInfo.processInfo.systemUptime
        let loaded = footprint()
        func require(_ condition: @autoclosure () -> Bool, _ label: String) throws {
            if !condition() { throw Failure(label) }
        }

        harness.type("zhongguo")
        let firstCandidates = ProcessInfo.processInfo.systemUptime
        try require(harness.candidates.first?.text == "中国", "zhongguo: 中国 should be first")
        harness.press(.space)
        try require(harness.host.text == "中国", "zhongguo: space commit")
        try require(harness.typing.commaTitle(before: harness.host.beforeInput) == "，", "Chinese comma label")
        harness.press(.comma)
        try require(harness.host.text == "中国，", "Chinese comma commit")
        print("zhongguo → 中国，")
        harness.reset()
        harness.press(.english)
        harness.type("abc")
        try require(harness.typing.commaTitle(before: harness.host.beforeInput) == ",", "English comma label")
        harness.press(.comma)
        try require(harness.host.text == "abc,", "English comma commit")
        print("English mode → abc,")
        harness.press(.english)
        harness.reset()

        for (keys, expected) in [("nihongo", "日本語"), ("tsunami", "津波"), ("computer", "computer")] {
            harness.type(keys)
            guard let index = harness.candidates.prefix(3).firstIndex(where: { $0.text == expected }) else {
                throw Failure("\(keys): \(expected) should be in the first three")
            }
            if keys == "nihongo" {
                try require(harness.candidates[index].note.contains("にほんご"), "nihongo: kana annotation")
            }
            harness.send(.select(index))
            try require(harness.host.text == expected, "\(keys): candidate commit")
            print("\(keys) → \(expected) (#\(index + 1))")
            harness.reset()
        }

        harness.type("zhongguo")
        harness.press(.numbers)
        harness.press(.digit("7"))
        try require(harness.host.text == "中国7", "123: commit candidate before the digit")
        print("123 → 中国7")
        harness.reset()

        harness.type("nihongox")
        harness.press(.backspace)
        try require(harness.typing.composition?.remaining == "nihongo", "backspace: remove last letter")
        harness.press(.enter)
        try require(harness.host.text == "nihongo", "enter: commit raw keys")
        print("⌫ / Enter → nihongo")
        harness.reset()

        let afterTyping = footprint()

        var xiaohe = settings
        xiaohe.scheme = "xiaohe"
        harness.typing.replaceSettings(xiaohe)
        try require(harness.typing.settings.scheme == "xiaohe", "scheme: Xiaohe")
        harness.type("xnhe")
        guard let xiao = harness.candidates.firstIndex(where: { $0.text == "小" && $0.coveredKeys == 2 }) else {
            throw Failure("xnhe: partial candidate 小")
        }
        harness.send(.select(xiao))
        try require(harness.typing.composition?.selected == "小" && harness.host.text.isEmpty, "xnhe: partial selection")
        harness.press(.backspace)
        try require(harness.typing.composition?.selected.isEmpty == true
                    && harness.typing.composition?.remaining == "xnhe", "backspace: undo partial selection")
        harness.send(.select(xiao))
        guard let he = harness.candidates.firstIndex(where: { $0.text == "和" }) else {
            throw Failure("xnhe: candidate 和")
        }
        harness.send(.select(he))
        try require(harness.host.text == "小和", "xnhe: complete partial composition")
        print("xnhe / ⌫ → 小和")

        harness.typing.replaceSettings(settings)
        var samples: [Double] = []
        for _ in 0..<20 {
            for sequence in ["zhongguo", "nihongo", "tsunami", "computer"] {
                harness.reset()
                for key in sequence.unicodeScalars {
                    let before = ProcessInfo.processInfo.systemUptime
                    harness.press(.letter(key))
                    samples.append((ProcessInfo.processInfo.systemUptime - before) * 1000)
                }
            }
        }
        samples.sort()
        func percentile(_ ratio: Double) -> Double {
            samples[Int(ceil(Double(samples.count) * ratio)) - 1]
        }
        print(String(format: "load_ms=%.2f load_through_zhongguo_candidates_ms=%.2f",
                     (ready - start) * 1000, (firstCandidates - start) * 1000))
        print(String(format: "key_ms p50=%.3f p95=%.3f n=%d", percentile(0.50), percentile(0.95), samples.count))
        guard let baseline, let loaded, let afterTyping else { throw Failure("TASK_VM_INFO failed") }
        for (stage, sample) in [("before_load", baseline), ("after_load", loaded), ("after_typing", afterTyping)] {
            print("memory stage=\(stage) phys_footprint_bytes=\(sample.bytes) ledger_phys_footprint_peak_bytes=\(sample.peakBytes)")
        }
        try commitTiming(harness, settings: settings, directory: directory)
        print("M14 self-test PASS")
    }

    private static func commitTiming(_ harness: Harness, settings: Settings, directory: URL) throws {
        #if os(macOS)
        let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
        let viewport = KeyboardViewport(size: size, hostWidth: size.width, targetHeight: size.height, scale: 3)!
        let layers = KeyboardLayers(viewport: viewport)
        let theme = KeyboardTheme(dark: false)
        func draw() {
            autoreleasepool {
                let composition = harness.typing.composition
                let items = composition?.candidates.map(CandidateItem.init) ?? []
                let bar = BarLayout(width: size.width, hasCandidates: !items.isEmpty, overlay: .keys)
                let strip = CandidateLayout(items: items, width: bar.content.width, theme: theme,
                                            highlightFirst: composition?.isActive == true)
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                layers.updateBar(bar, expanded: false, warning: nil, theme: theme)
                layers.updateCandidates(strip, visible: CGRect(origin: .zero, size: bar.content.size),
                                        expanded: false, theme: theme)
                CATransaction.commit()
            }
        }
        #else
        func draw() {}
        #endif

        let learningFile = directory.appendingPathComponent("memory.log").path
        func journalSize() -> UInt64 {
            ((try? FileManager.default.attributesOfItem(atPath: learningFile)[.size]) as? NSNumber)?.uint64Value ?? 0
        }
        for (learning, predict) in [(false, false), (true, false), (true, true)] {
            var mode = settings
            mode.incognito = !learning
            mode.predictAfterCommit = predict
            guard harness.typing.replaceSettings(mode), harness.typing.memoryAttached else {
                throw Failure("commit timing: temporary learning store unavailable")
            }
            let previousSize = journalSize()
            for (method, keys) in [("space", "zhongguo"), ("candidate", "nihongo")] {
                var commit: [Double] = []
                var ready: [Double] = []
                var drawing: [Double] = []
                var selection: [Double] = []
                var writes: [Double] = []
                var queries: [Double] = []
                var hostCalls = 0
                for sample in 0..<44 {
                    let warm = sample >= 4
                    harness.reset()
                    // Alternate a published mark with a commit inside the coalescing window.
                    if sample.isMultiple(of: 2) { harness.type(keys) }
                    else { for key in keys.unicodeScalars { harness.type(key, deferReading: true) } }
                    let action: InputAction
                    if method == "space" { action = .key(Key(character: " "), 0) }
                    else {
                        guard let index = harness.candidates.dropFirst().indices.first(where: {
                            harness.candidates[$0].coveredKeys == keys.utf8.count
                        }) else { throw Failure("commit timing: no alternative full candidate") }
                        action = .select(index)
                    }
                    draw()
                    harness.host.editCount = 0
                    harness.host.committedAt = nil
                    let before = ProcessInfo.processInfo.systemUptime
                    harness.send(action, deferPrediction: true)
                    guard let committedAt = harness.host.committedAt, !harness.host.text.isEmpty else {
                        throw Failure("commit timing: no host commit")
                    }
                    let drawingAt = ProcessInfo.processInfo.systemUptime
                    draw()
                    var drawTime = ProcessInfo.processInfo.systemUptime - drawingAt
                    let predictionTime = harness.typing.publishPendingPrediction()
                    if harness.typing.composition?.isPredicting == true {
                        let started = ProcessInfo.processInfo.systemUptime
                        draw()
                        drawTime += ProcessInfo.processInfo.systemUptime - started
                    }
                    let drawnAt = ProcessInfo.processInfo.systemUptime
                    if predict, method == "space" {
                        guard harness.typing.composition?.isPredicting == true else {
                            throw Failure("commit timing: no prediction after 中国")
                        }
                        if warm { ready.append((drawnAt - before) * 1000) }
                    }
                    if warm {
                        commit.append((committedAt - before) * 1000)
                        drawing.append(drawTime * 1000)
                        selection.append((harness.typing.lastEngineKeyTime ?? 0) * 1000)
                        if learning { writes.append(harness.typing.lastLearningTime * 1000) }
                        if let predictionTime { queries.append(predictionTime * 1000) }
                        hostCalls += harness.host.editCount
                    }
                }
                let labels = "method=\(method) learning=\(learning ? 1 : 0) prediction=\(predict ? 1 : 0)"
                printPercentiles("commit_ms", commit, labels: "\(labels) host_calls=\(hostCalls)")
                if !ready.isEmpty { printPercentiles("prediction_ready_ms", ready, labels: labels) }
                printPercentiles("commit_engine_ms", selection, labels: labels)
                if !writes.isEmpty { printPercentiles("commit_learning_ms", writes, labels: labels) }
                if !queries.isEmpty { printPercentiles("prediction_query_ms", queries, labels: labels) }
                #if os(macOS)
                printPercentiles("candidate_draw_ms", drawing, labels: labels)
                #endif
            }
            if learning, journalSize() <= previousSize {
                throw Failure("commit timing: learning journal did not grow")
            }
        }
    }

    private static func printPercentiles(_ name: String, _ samples: [Double], labels: String) {
        let sorted = samples.sorted()
        let p50 = sorted[Int(ceil(Double(sorted.count) * 0.50)) - 1]
        let p95 = sorted[Int(ceil(Double(sorted.count) * 0.95)) - 1]
        print(String(format: "%@ p50=%.3f p95=%.3f n=%d %@", name, p50, p95, sorted.count, labels))
    }
}

final class DiagnosticHost: InputHost {
    var text = ""
    var marked: String?
    var committedAt: TimeInterval?
    var editCount = 0
    var beforeInput: String? { text }
    var hasSelection: Bool { false }
    func insertText(_ text: String) {
        editCount += 1
        self.text += text
        committedAt = ProcessInfo.processInfo.systemUptime
    }
    func setMarkedText(_ text: String, selectedRange: NSRange) { editCount += 1; marked = text }
    func unmarkText() {
        editCount += 1
        if let marked, !marked.isEmpty {
            text += marked
            committedAt = ProcessInfo.processInfo.systemUptime
        }
        marked = nil
    }
    func deleteBackward() { if !text.isEmpty { text.removeLast() } }
}

final class Harness {
    let typing: Typing
    let host = DiagnosticHost()
    private(set) var keys = KeyState()
    var candidates: [Candidate] { typing.composition?.candidates ?? [] }

    init(dictionary: URL, settings: Settings, directory: URL? = nil) {
        typing = Typing(dictionary: dictionary, directory: directory, settings: settings)
    }

    func press(_ key: KeyboardKey) {
        if let action = keys.tap(key, at: ProcessInfo.processInfo.systemUptime) { send(action) }
    }

    func send(_ action: InputAction, deferPrediction: Bool = false) {
        typing.send(action, to: host, deferPrediction: deferPrediction)
    }

    func type(_ text: String) {
        for scalar in text.unicodeScalars { press(.letter(scalar)) }
    }

    func type(_ scalar: Unicode.Scalar, deferReading: Bool) {
        typing.send(.key(Key(character: scalar), 0), to: host, deferReading: deferReading)
    }

    func reset() {
        send(.finish)
        host.text = ""
        keys = KeyState()
    }
}
