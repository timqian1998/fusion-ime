import Darwin
import Foundation
import FusionKit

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
        let harness = Harness(dictionary: dictionary, settings: settings)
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
        print("M14 self-test PASS")
    }
}

final class DiagnosticHost: InputHost {
    var text = ""
    var marked: String?
    var beforeInput: String? { text }
    var hasSelection: Bool { false }
    func insertText(_ text: String) { self.text += text }
    func setMarkedText(_ text: String, selectedRange: NSRange) { marked = text }
    func unmarkText() {
        if let marked { text += marked }
        marked = nil
    }
    func deleteBackward() { if !text.isEmpty { text.removeLast() } }
}

final class Harness {
    let typing: Typing
    let host = DiagnosticHost()
    private(set) var keys = KeyState()
    var candidates: [Candidate] { typing.composition?.candidates ?? [] }

    init(dictionary: URL, settings: Settings) {
        typing = Typing(dictionary: dictionary, settings: settings)
    }

    func press(_ key: KeyboardKey) {
        if let action = keys.tap(key, at: ProcessInfo.processInfo.systemUptime) { send(action) }
    }

    func send(_ action: InputAction) { typing.send(action, to: host) }

    func type(_ text: String) {
        for scalar in text.unicodeScalars { press(.letter(scalar)) }
    }

    func reset() {
        send(.finish)
        host.text = ""
        keys = KeyState()
    }
}
