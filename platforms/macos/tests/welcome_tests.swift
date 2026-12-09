import AppKit
import XCTest
import FusionKit
@testable import FusionInputMethod

final class WelcomeTests: XCTestCase {
    func testStageFollowsWhereTheAppIsAndWhetherItWasAdded() {
        var asked = 0
        func stage(_ path: String, added: Bool) -> Welcome.Stage? {
            Welcome.stage(bundle: URL(fileURLWithPath: path, isDirectory: true)) { asked += 1; return added }
        }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        for path in ["/Volumes/Fusion IME 1.0.0/FusionIME.app", "\(home)/Downloads/FusionIME.app",
                     "/Applications/FusionIME.app",
                     "/private/var/folders/xy/T/AppTranslocation/0000/d/FusionIME.app"] {
            XCTAssertEqual(stage(path, added: true), .notInstalled, path)
        }
        XCTAssertEqual(asked, 0, "没装好时不用查输入法列表")
        for folder in ["/Library/Input Methods", "\(home)/Library/Input Methods"] {
            XCTAssertEqual(stage("\(folder)/FusionIME.app", added: false), .notAdded, folder)
            XCTAssertNil(stage("\(folder)/FusionIME.app", added: true), folder)
        }
        XCTAssertEqual(asked, 4)
        XCTAssertFalse(Welcome.inputModeAdded(bundleIdentifier: "io.github.example.not-an-input-method"))
    }

    func testWelcomeWindowExplainsEachStage() {
        for stage in [Welcome.Stage.notInstalled, .notAdded] {
            let welcome = WelcomeWindow(stage: stage, openURL: { _ in }, showGuide: {})
            XCTAssertEqual(welcome.window.title, "欢迎使用融合输入法")
            let steps = Welcome.steps(stage)
            XCTAssertEqual(welcome.texts, ["欢迎使用融合输入法", Welcome.lead(stage)]
                + steps.enumerated().flatMap { ["\($0.offset + 1).", $0.element] } + [Welcome.note(stage)])
            XCTAssertTrue(steps.contains { $0.hasPrefix("点「打开键盘设置」，在「文字输入」里点「输入法」旁边的「编辑…」") })
            XCTAssertEqual([welcome.keyboardSettings.title, welcome.guide.title, welcome.done.title],
                           ["打开键盘设置", "打开使用指南", "好"])
            XCTAssertEqual(welcome.done.keyEquivalent, "\r")
            let size = welcome.window.contentRect(forFrameRect: welcome.window.frame).size
            XCTAssertEqual(size.width, 500, accuracy: 1)
            XCTAssertGreaterThan(size.height, 200)
            XCTAssertLessThan(size.height, 480)
        }
        XCTAssertTrue(Welcome.steps(.notInstalled)[0].contains("拖到 dmg 里的「Input Methods」文件夹"))
        XCTAssertTrue(Welcome.steps(.notInstalled)[1].contains("注销"))
        XCTAssertTrue(Welcome.note(.notAdded).contains("先注销再重新登录"))
    }

    func testButtonsOpenSettingsAndGuideAndKeepTheWindow() {
        var opened: [URL] = []
        var guides = 0
        let welcome = WelcomeWindow(stage: .notAdded, openURL: { opened.append($0) }, showGuide: { guides += 1 })
        welcome.window.orderFrontRegardless()
        welcome.keyboardSettings.performClick(nil)
        XCTAssertEqual(opened, [Welcome.keyboardSettingsURL])
        XCTAssertTrue(welcome.window.isVisible)
        welcome.guide.performClick(nil)
        XCTAssertEqual(guides, 1)
        XCTAssertTrue(welcome.window.isVisible)
        welcome.done.performClick(nil)
        XCTAssertFalse(welcome.window.isVisible)

        // The address belongs to System Settings; checked without opening it.
        XCTAssertEqual(NSWorkspace.shared.urlForApplication(toOpen: Welcome.keyboardSettingsURL)
            .flatMap { Bundle(url: $0)?.bundleIdentifier }, "com.apple.systempreferences")
    }

    func testBeforeTheInstallItQuitsOnlyAfterTheLastWindow() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = SettingsFile(url: directory.appendingPathComponent("settings.json"))
        let schemes = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("data/shuangpin_schemes.json")
        let fresh = Welcome.guideScheme(file: file, schemesURL: schemes)
        XCTAssertEqual(fresh.id, "quanpin")
        XCTAssertEqual(fresh.name, "全拼")
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.url.path), "没装好时不写设置文件，第一次提示照常出现")
        var settings = Settings()
        settings.scheme = "xiaohe"
        try file.save(settings)
        let upgraded = Welcome.guideScheme(file: file, schemesURL: schemes)
        XCTAssertEqual(upgraded.id, "xiaohe")
        XCTAssertEqual(upgraded.name, "小鹤双拼")

        var quits = 0
        let closing = Welcome.afterLastWindow { quits += 1 }
        defer { NotificationCenter.default.removeObserver(closing) }
        let welcome = WelcomeWindow.show(stage: .notInstalled) {
            GuideWindow.show(scheme: upgraded.id, schemeName: upgraded.name, returningTo: nil)
        }
        welcome.guide.performClick(nil)
        let guide = try XCTUnwrap(GuideWindow.shown)
        XCTAssertEqual(guide.scheme, "xiaohe")
        XCTAssertTrue(guide.texts.contains { $0.contains("vsgorf") })

        welcome.done.performClick(nil)
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        XCTAssertEqual(quits, 0, "指南还开着")
        XCTAssertNil(WelcomeWindow.shown)
        guide.done.performClick(nil)
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        XCTAssertEqual(quits, 1)
        XCTAssertNil(GuideWindow.shown)
    }
}
