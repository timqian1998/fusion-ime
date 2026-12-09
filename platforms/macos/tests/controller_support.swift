import AppKit
import Carbon
import FusionKit
import InputMethodKit
import XCTest
@testable import FusionInputMethod

/// Controller test helpers, shared by the controller tests and the usage
/// guide tests (M27). Every runtime uses a scratch settings file and the
/// fixture dictionary in FUSION_IME_TEST_DICT.
extension XCTestCase {
    func shiftTap(_ controller: FusionInputController, _ host: RecordingClient,
                  keyCode: UInt16 = UInt16(kVK_Shift), at time: TimeInterval) {
        XCTAssertFalse(modifier(controller, host, keyCode: keyCode, flags: .shift, at: time))
        XCTAssertFalse(modifier(controller, host, keyCode: keyCode, flags: [], at: time + 0.15))
    }

    @discardableResult
    func modifier(_ controller: FusionInputController, _ host: RecordingClient,
                  keyCode: UInt16 = UInt16(kVK_Shift), flags: NSEvent.ModifierFlags,
                  at time: TimeInterval) -> Bool {
        guard let event = NSEvent.keyEvent(with: .flagsChanged, location: .zero, modifierFlags: flags,
                                           timestamp: time, windowNumber: 0, context: nil, characters: "",
                                           charactersIgnoringModifiers: "", isARepeat: false, keyCode: keyCode) else {
            XCTFail("could not create flagsChanged event")
            return false
        }
        return controller.handle(event, client: host)
    }

    func withController(now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
                        realSchemes: Bool = false, predictionAfterCommit: Bool = true, dictionary: URL? = nil,
                        _ test: (FusionInputController, RecordingClient) throws -> Void) throws {
        let dict = try dictionary ?? URL(fileURLWithPath: XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"]),
                                         isDirectory: true)
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        var settings = Settings()
        settings.predictAfterCommit = true
        try file.save(settings)
        var catalog = scratch.appendingPathComponent("schemes.json")
        if realSchemes {
            catalog = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
                .deletingLastPathComponent().deletingLastPathComponent()
                .appendingPathComponent("data/shuangpin_schemes.json")
        } else {
            try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
        }
        let runtime = try InputMethodRuntime(file: file, dictionary: dict, schemesURL: catalog, now: now,
                                             predictionAfterCommit: predictionAfterCommit)
        XCTAssertNotNil(runtime.dictionaryLocation)
        InputMethodRuntime.shared = runtime
        defer { InputMethodRuntime.shared = nil }
        let host = RecordingClient()
        let controller = try XCTUnwrap(FusionInputController(server: nil, delegate: nil, client: nil))
        // Another app's password field turns secure input on for the whole
        // session, which makes the controller pass every key through.
        controller.secureInputEnabled = { false }
        defer { controller.inputControllerWillClose() }
        try test(controller, host)
    }

    func type(_ characters: String, _ controller: FusionInputController, _ host: RecordingClient) throws {
        for character in characters {
            XCTAssertTrue(try key(String(character), controller, host))
        }
    }

    func key(_ characters: String, _ controller: FusionInputController, _ host: RecordingClient,
             modifiers: NSEvent.ModifierFlags = [], keyCode: UInt16 = 0,
             timestamp: TimeInterval = 0) throws -> Bool {
        let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: modifiers,
                                                  timestamp: timestamp, windowNumber: 0, context: nil, characters: characters,
                                                  charactersIgnoringModifiers: characters, isARepeat: false, keyCode: keyCode))
        return controller.handle(event, client: host)
    }
}

final class RecordingClient: NSObject, IMKTextInput {
    private let buffer = NSMutableString()
    private var selection = NSRange(location: 0, length: 0)
    private var mark = NSRange(location: NSNotFound, length: 0)
    private(set) var markUpdates = 0
    private(set) var contextReads = 0
    private(set) var anchors: [Int] = []
    private(set) var insertionRanges: [NSRange] = []
    var text: String { buffer as String }
    var markedText: String { mark.location == NSNotFound ? "" : buffer.substring(with: mark) }

    func move(to location: Int) { selection = NSRange(location: location, length: 0) }
    func selectedRange() -> NSRange { selection }
    func markedRange() -> NSRange { mark }
    // macOS 26 returns a fresh identifier on every call; the controller must
    // not treat that as a client switch (M13).
    func uniqueClientIdentifierString() -> String! { UUID().uuidString }
    func attributedSubstring(from range: NSRange) -> NSAttributedString! {
        contextReads += 1
        return NSAttributedString(string: buffer.substring(with: range))
    }

    func insertText(_ value: Any!, replacementRange: NSRange) {
        let text = value as! String
        insertionRanges.append(replacementRange)
        let target = replacement(for: replacementRange)
        buffer.replaceCharacters(in: target, with: text)
        move(to: target.location + text.utf16.count)
        mark = NSRange(location: NSNotFound, length: 0)
    }

    func setMarkedText(_ value: Any!, selectionRange: NSRange, replacementRange: NSRange) {
        let text = (value as? NSAttributedString)?.string ?? value as! String
        let target = replacement(for: replacementRange)
        buffer.replaceCharacters(in: target, with: text)
        mark = NSRange(location: target.location, length: text.utf16.count)
        move(to: target.location + selectionRange.location)
        markUpdates += 1
    }

    private func replacement(for range: NSRange) -> NSRange {
        if range.location != NSNotFound { return range }
        return mark.location == NSNotFound ? selection : mark
    }

    func attributes(forCharacterIndex index: Int, lineHeightRectangle rect: UnsafeMutablePointer<NSRect>!) -> [AnyHashable: Any]! {
        XCTAssertEqual(index, 0)
        anchors.append(mark.location == NSNotFound ? selection.location : mark.location)
        return [:]
    }

    func length() -> Int { buffer.length }
    func windowLevel() -> CGWindowLevel { 0 }
    func bundleIdentifier() -> String! { "io.github.timqian1998.fusionime.tests" }
    func supportsUnicode() -> Bool { true }
    func supportsProperty(_ property: TSMDocumentPropertyTag) -> Bool { false }
    func overrideKeyboard(withKeyboardNamed name: String!) {}
    func selectMode(_ modeIdentifier: String!) {}
    func validAttributesForMarkedText() -> [Any]! { [] }
    func characterIndex(for point: NSPoint, tracking mode: IMKLocationToOffsetMappingMode,
                        inMarkedRange: UnsafeMutablePointer<ObjCBool>!) -> Int { NSNotFound }
    func string(from range: NSRange, actualRange: NSRangePointer!) -> String! {
        actualRange?.pointee = range
        return buffer.substring(with: range)
    }
    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer!) -> NSRect { .zero }
}
