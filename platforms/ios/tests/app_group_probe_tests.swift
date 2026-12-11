import CoreFoundation
import Foundation
import KeyboardKit
import XCTest

final class AppGroupProbeTests: XCTestCase {
    func testReadsAppMarkerAndRemovesWriteProbe() throws {
        let container = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: container) }
        try AppGroupProbe.writeAppMarker(in: container, version: "1.2.3", date: Date(timeIntervalSince1970: 0))

        let result = AppGroupProbe.check(in: container)
        XCTAssertTrue(result.container)
        XCTAssertTrue(result.read)
        XCTAssertTrue(result.write)
        let directory = container.appendingPathComponent("fusion-ime")
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: directory.path), ["app-group-version.txt"])
        let marker = directory.appendingPathComponent("app-group-version.txt")
        XCTAssertEqual(try String(contentsOf: marker, encoding: .utf8), "1.2.3\n1970-01-01T00:00:00Z\n")
    }

    func testUnavailableContainerAndMissingMarkerAreDistinguished() {
        let unavailable = AppGroupProbe.check(in: nil)
        XCTAssertFalse(unavailable.container)
        XCTAssertFalse(unavailable.read)
        XCTAssertFalse(unavailable.write)

        let container = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: container) }
        let missing = AppGroupProbe.check(in: container)
        XCTAssertTrue(missing.container)
        XCTAssertFalse(missing.read)
        XCTAssertTrue(missing.write)
    }

    func testPerformanceReportUsesGivenDirectoryAndKeepsTwentyNumericAppearances() throws {
        let container = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: container) }
        let directory = container.appendingPathComponent("Library/Application Support/fusion-ime", isDirectory: true)
        let report = directory.appendingPathComponent("keyboard-perf.json")
        XCTAssertThrowsError(try KeyboardPerformance().save(in: nil))

        for count in 1...22 {
            var performance = KeyboardPerformance()
            for _ in 0..<count { performance.recordKey() }
            performance.edgeTouchesRecognizersChanged = 2
            performance.recordPress(at: 1, submittedAt: 1.008)
            for elapsed in [9.0, 20, 16, 1, 30, 2] { performance.recordDraw(milliseconds: elapsed) }
            performance.recordMark(duration: 0.005, keyAt: 1, returnedAt: 1.040)
            try performance.save(in: directory)
        }

        func hasOnlyNumbers(_ value: Any) -> Bool {
            if let array = value as? [Any] { return array.allSatisfy(hasOnlyNumbers) }
            if let object = value as? [String: Any] { return object.values.allSatisfy(hasOnlyNumbers) }
            guard let number = value as? NSNumber else { return false }
            return CFGetTypeID(number) != CFBooleanGetTypeID()
        }
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: directory.path).sorted(),
                       ["keyboard-perf.json", "keyboard-perf.lock"])
        let data = try Data(contentsOf: report)
        let reports = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [[String: Any]])
        XCTAssertTrue(hasOnlyNumbers(reports))
        XCTAssertEqual(reports.compactMap { $0["key_count"] as? Int }, Array(3...22))
        let last = try XCTUnwrap(reports.last)
        XCTAssertEqual(last["slow_keys"] as? Int, 2)
        XCTAssertEqual(last["edge_touches_recognizers_changed"] as? Int, 2)
        let draw = try XCTUnwrap(last["key_to_draw_ms"] as? [String: Any])
        XCTAssertEqual(draw["p50"] as? Double, 9)
        XCTAssertEqual(draw["p95"] as? Double, 30)
        XCTAssertEqual(draw["max"] as? Double, 30)
        XCTAssertEqual(draw["first_five"] as? [Double], [9, 20, 16, 1, 30])
        let press = try XCTUnwrap(last["press_to_popup_ms"] as? [String: Any])
        XCTAssertEqual(try XCTUnwrap(press["p50"] as? Double), 8, accuracy: 0.001)
        let mark = try XCTUnwrap(last["set_marked_text_ms"] as? [String: Any])
        XCTAssertEqual(mark["p50"] as? Double, 5)
        let latency = try XCTUnwrap(last["key_to_marked_text_ms"] as? [String: Any])
        XCTAssertEqual(try XCTUnwrap(latency["p50"] as? Double), 40, accuracy: 0.001)
    }
}
