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
}
