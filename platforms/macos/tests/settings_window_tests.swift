import AppKit
import FusionKit
import XCTest
@testable import FusionInputMethod

extension SettingsForm {
    /// Send a control's action the way a click does, without a display.
    func send(_ control: NSControl) {
        guard let action = control.action else { return XCTFail("control has no action") }
        _ = control.target?.perform(action, with: control)
    }

    func toggle(_ button: NSButton) {
        button.state = button.state == .on ? .off : .on
        send(button)
    }

    func choose(_ popup: NSPopUpButton, _ title: String) {
        XCTAssertNotNil(popup.item(withTitle: title), title)
        popup.selectItem(withTitle: title)
        send(popup)
    }
}

final class SettingsWindowTests: XCTestCase {
    func testEveryControlSavesImmediately() throws {
        try withRuntime { runtime in
            let form = SettingsForm(runtime: runtime)
            var changes = 0
            form.onChange = { changes += 1 }
            func saved() throws -> Settings { try runtime.file.load() }

            XCTAssertEqual(form.window.title, "融合输入法设置")
            XCTAssertEqual(form.scheme.itemTitles, runtime.schemes.map(\.name))
            XCTAssertEqual(Array(form.scheme.itemTitles.prefix(3)), ["全拼", "小鹤双拼", "微软双拼"])
            XCTAssertEqual(form.scheme.titleOfSelectedItem, "全拼")
            XCTAssertEqual(form.candidateSize.itemTitles, ["小", "中", "大", "特大"])
            XCTAssertEqual(form.shiftToggle.itemTitles, ["左右都可以", "只用左 Shift", "只用右 Shift", "关闭"])
            XCTAssertEqual(form.fuzzy.map(\.title), Settings.fuzzyGroups)
            XCTAssertEqual(form.chinese.state, .on)
            XCTAssertFalse(form.chinese.isEnabled)
            XCTAssertFalse(form.showShapeCodes.isEnabled)
            // M23: macOS has no after-commit prediction setting.
            func buttonTitles(in view: NSView) -> [String] {
                ((view as? NSButton).map { [$0.title] } ?? []) + view.subviews.flatMap(buttonTitles)
            }
            let buttons = buttonTitles(in: try XCTUnwrap(form.window.contentView))
            XCTAssertTrue(buttons.contains("自动纠错"))
            XCTAssertFalse(buttons.contains("上屏后联想"))

            form.choose(form.scheme, "搜狗双拼")
            XCTAssertEqual(try saved().scheme, "sougou")
            form.choose(form.scheme, "小鹤双拼")
            XCTAssertEqual(try saved().scheme, "xiaohe")
            form.choose(form.candidateSize, "大")
            XCTAssertEqual(try saved().candidateSize, .large)
            form.choose(form.candidateSize, "特大")
            XCTAssertEqual(try saved().candidateSize, .extraLarge)

            form.choose(form.auxiliary, "部首（内置）")
            XCTAssertEqual(try saved().auxiliary, true)
            XCTAssertEqual(try saved().auxiliaryScheme, .radical)
            XCTAssertTrue(form.showShapeCodes.isEnabled)
            form.toggle(form.showShapeCodes)
            XCTAssertTrue(try saved().showShapeCodes)
            form.choose(form.auxiliary, "关")
            XCTAssertEqual(try saved().auxiliary, false)
            XCTAssertFalse(form.showShapeCodes.isEnabled)
            form.toggle(form.showShapeCodes)
            XCTAssertTrue(try saved().showShapeCodes, "ignored while auxiliary codes are off")
            XCTAssertEqual(form.showShapeCodes.state, .on)

            XCTAssertEqual(form.punctuation.itemTitles, ["跟着语言", "总是全角"])
            form.choose(form.punctuation, "总是全角")
            XCTAssertEqual(try saved().punctuation, .alwaysFullwidth)
            form.toggle(form.punctuationRepeat)
            XCTAssertFalse(try saved().punctuationRepeat)
            form.choose(form.shiftToggle, "只用右 Shift")
            XCTAssertEqual(try saved().shiftToggle, .right)
            func labels(in view: NSView) -> [String] {
                ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(labels)
            }
            // M34: the wording is the same as on Windows (T76).
            let shown = labels(in: try XCTUnwrap(form.window.contentView))
            for title in ["翻页", "PageUp、PageDown 始终可用", "第一页按减号，仍打日语长音", "Shift + 逗号、Shift + 句号"] {
                XCTAssertTrue(shown.contains(title), title)
            }
            let paging = [form.pagingArrows, form.pagingMinusEqual, form.pagingBrackets]
            XCTAssertEqual(paging.map(\.title), ["方向键 ← →", "减号、等号 - =", "书名号键《 》"])
            XCTAssertEqual(paging.map(\.state), [.on, .on, .on])
            let pagingFields: [KeyPath<Settings, Bool>] = [\.pagingArrows, \.pagingMinusEqual, \.pagingBrackets]
            for (index, button) in paging.enumerated() {
                form.toggle(button)
                let settings = try saved()
                XCTAssertEqual(pagingFields.map { settings[keyPath: $0] }, (0..<3).map { $0 > index }, button.title)
                XCTAssertEqual(button.state, .off)
            }
            form.toggle(form.japanese)
            XCTAssertFalse(try saved().japanese)
            form.toggle(form.english)
            XCTAssertFalse(try saved().english)
            form.toggle(form.autocorrect)
            XCTAssertFalse(try saved().autocorrect)

            form.toggle(form.fuzzy[3])
            XCTAssertEqual(try saved().fuzzy, ["n-l"])
            form.toggle(form.fuzzy[0])
            XCTAssertEqual(try saved().fuzzy, ["z-zh", "n-l"])
            form.send(form.allFuzzy)
            XCTAssertEqual(try saved().fuzzy, Settings.fuzzyGroups)
            XCTAssertTrue(form.fuzzy.allSatisfy { $0.state == .on })
            form.send(form.noFuzzy)
            XCTAssertEqual(try saved().fuzzy, [])
            XCTAssertEqual(changes, 21)

            // The window follows changes made elsewhere, e.g. from the menu.
            var settings = runtime.settings
            settings.candidateSize = .small
            settings.scheme = "weiruan"
            runtime.save(settings)
            form.reload()
            XCTAssertEqual(form.candidateSize.titleOfSelectedItem, "小")
            XCTAssertEqual(form.scheme.titleOfSelectedItem, "微软双拼")
        }
    }

    func testWindowCanShowWhileTheInputMethodIsInactive() throws {
        try withRuntime { runtime in
            // macOS 26 may refuse to activate the input method (M13).
            let window = SettingsForm(runtime: runtime).window
            XCTAssertTrue(window.styleMask.contains(.nonactivatingPanel))
            XCTAssertFalse(window.hidesOnDeactivate)
            XCTAssertEqual(window.level, .floating)
        }
    }

    func testDoneClosesTheWindow() throws {
        try withRuntime { runtime in
            let form = SettingsForm(runtime: runtime)
            XCTAssertEqual(form.done.keyEquivalent, "\r")
            form.window.orderFront(nil)
            XCTAssertTrue(form.window.isVisible)
            form.send(form.done)
            XCTAssertFalse(form.window.isVisible)
        }
    }

    private func withRuntime(_ test: (InputMethodRuntime) throws -> Void) throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let catalog = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("data/shuangpin_schemes.json")
        let runtime = try InputMethodRuntime(file: SettingsFile(url: scratch.appendingPathComponent("settings.json")),
                                             dictionary: URL(fileURLWithPath: path, isDirectory: true), schemesURL: catalog)
        try test(runtime)
    }
}
