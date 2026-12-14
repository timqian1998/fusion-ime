import CoreGraphics
import CoreText
import Foundation
import XCTest
@testable import FusionKit
@testable import FusionInputMethod

final class FusionKitTests: XCTestCase {
    func testKeyTranslation() {
        for (characters, kind) in [
            ("\u{7f}", Key.Kind.backspace), ("\u{8}", .backspace), ("\u{1b}", .escape),
            ("\r", .enter), ("\u{3}", .enter), ("\t", .tab), ("\u{19}", .tab),
            ("\u{f702}", .left), ("\u{f703}", .right), ("\u{f700}", .up), ("\u{f701}", .down),
            ("\u{f72c}", .pageUp), ("\u{f72d}", .pageDown),
        ] {
            XCTAssertEqual(Key(characters: characters, ignoringModifiers: nil, modifiers: [.shift, .repeating]),
                           Key(kind, modifiers: [.shift, .repeating]))
        }
        XCTAssertEqual(Key(characters: "X", ignoringModifiers: "x", modifiers: .shift),
                       Key(character: "X", modifiers: .shift))
        XCTAssertEqual(Key(characters: "\u{0}", ignoringModifiers: ".", modifiers: .control),
                       Key(character: ".", modifiers: .control))
        XCTAssertEqual(Key(characters: ";", ignoringModifiers: nil), Key(character: ";"))
        XCTAssertTrue(Key(character: "X").isLetter)
        XCTAssertFalse(Key(character: ",").isLetter)
        XCTAssertTrue(Key(character: "!", modifiers: .shift).isPunctuation)
        XCTAssertFalse(Key(character: ".", modifiers: .control).isPunctuation)
        XCTAssertNil(Key(characters: "日本", ignoringModifiers: nil))
        XCTAssertNil(Key(characters: "\u{f728}", ignoringModifiers: nil))
        XCTAssertNil(Key(characters: nil, ignoringModifiers: nil))
    }

    func testCompositionLimitConsumesOverflowAndClearsOnBackspaceCommitAndEscape() throws {
        let session = try fixture().makeSession()
        let keys = String(repeating: "zhongguo", count: 16)
        let full = try type(keys, using: session)
        XCTAssertTrue(full.isCompositionFull)
        let overflow = try type("abcd", using: session)
        XCTAssertEqual(overflow, full)
        XCTAssertTrue(overflow.commit.isEmpty)
        let reduced = try session.key(Key(.backspace))
        XCTAssertFalse(reduced.isCompositionFull)
        XCTAssertEqual(reduced.remaining, String(keys.dropLast()))
        XCTAssertTrue(try session.key(Key(character: "o")).isCompositionFull)
        let committed = try session.key(Key(.enter))
        XCTAssertFalse(committed.isCompositionFull)
        XCTAssertEqual(committed.commit, keys)
        XCTAssertTrue(try type(keys, using: session).isCompositionFull)
        let cancelled = try session.key(Key(.escape))
        XCTAssertFalse(cancelled.isCompositionFull)
        XCTAssertFalse(cancelled.isActive)
        XCTAssertTrue(cancelled.commit.isEmpty)
    }

    func testCompositionLimitCountsPartiallySelectedKeys() throws {
        let engine = try fixture()
        var settings = Settings()
        settings.scheme = "xiaohe"
        try engine.update(settings)
        let session = try engine.makeSession()
        let initial = try type("xnhe", using: session)
        let index = try XCTUnwrap(initial.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
        let partial = try session.select(index, context: InputContext())
        XCTAssertEqual(partial.selected, "小")
        let full = try type(String(repeating: "a", count: 124), using: session)
        XCTAssertTrue(full.isCompositionFull)
        XCTAssertEqual(full.selected, "小")
        XCTAssertEqual(full.remaining.utf8.count, 126)
        XCTAssertEqual(try session.key(Key(character: "z")), full)
        XCTAssertFalse(try session.key(Key(.backspace)).isCompositionFull)
    }

    func testContinuousCornersStayInsideTheRectAndEaseIntoTheEdges() {
        let rect = CGRect(x: 0.5, y: 0.5, width: 400, height: 64)
        let path = CandidateRenderer.continuousRoundedRect(rect, radius: CandidateRenderer.panelCornerRadius)
        XCTAssertEqual(path.boundingBoxOfPath.minX, rect.minX, accuracy: 0.001)
        XCTAssertEqual(path.boundingBoxOfPath.maxX, rect.maxX, accuracy: 0.001)
        XCTAssertEqual(path.boundingBoxOfPath.minY, rect.minY, accuracy: 0.001)
        XCTAssertEqual(path.boundingBoxOfPath.maxY, rect.maxY, accuracy: 0.001)
        XCTAssertTrue(path.contains(CGPoint(x: rect.midX, y: rect.midY)))
        for vertex in [CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
                       CGPoint(x: rect.minX, y: rect.maxY), CGPoint(x: rect.maxX, y: rect.maxY)] {
            let inward = CGPoint(x: vertex.x == rect.minX ? 1 : -1, y: vertex.y == rect.minY ? 1 : -1)
            let corner = CGPoint(x: vertex.x + inward.x * 3, y: vertex.y + inward.y * 3)
            XCTAssertFalse(path.contains(corner), "corner \(vertex) is cut away")
        }
        XCTAssertTrue(path.contains(CGPoint(x: rect.midX, y: rect.minY + 0.25)), "straight middle of the edge")

        // Unlike a circular arc, the curve already bends before it is one
        // radius from the vertex. With r = 100: 90 along the edge, a circle
        // is 0.5 in from the edge, the continuous curve 1.6.
        let big = CandidateRenderer.continuousRoundedRect(CGRect(x: 0, y: 0, width: 400, height: 300), radius: 100)
        let circle = CGPath(roundedRect: CGRect(x: 0, y: 0, width: 400, height: 300), cornerWidth: 100,
                            cornerHeight: 100, transform: nil)
        let probe = CGPoint(x: 90, y: 1)
        XCTAssertTrue(circle.contains(probe))
        XCTAssertFalse(big.contains(probe))

        // Small shapes clamp the radius so the corners never overlap.
        let pill = CandidateRenderer.continuousRoundedRect(CGRect(x: 0, y: 0, width: 50, height: 20), radius: 40)
        XCTAssertEqual(pill.boundingBoxOfPath.width, 50, accuracy: 0.001)
        XCTAssertEqual(pill.boundingBoxOfPath.height, 20, accuracy: 0.001)
        XCTAssertTrue(pill.contains(CGPoint(x: 25, y: 0.5)), "the long edges keep a straight middle")
    }

    func testLongReadingLineDrawsTheLastKeys() throws {
        let session = try fixture().makeSession()
        let suffix = "XYZW"
        let keys = String(repeating: "Abcdefghij", count: 12) + suffix
        let composition = try type(keys, using: session)
        let layout = CandidateRenderer.layout(composition, size: .medium, maxWidth: 250)
        XCTAssertEqual(layout.headerText, keys)
        let line = try XCTUnwrap(CandidateRenderer.visibleHeader(layout, limit: 200, palette: CandidatePalette(dark: false)))
        let runs = CTLineGetGlyphRuns(line) as! [CTRun]
        let visibleIndices = Set(runs.flatMap { run -> [CFIndex] in
            var indices = [CFIndex](repeating: 0, count: CTRunGetGlyphCount(run))
            CTRunGetStringIndices(run, CFRange(location: 0, length: 0), &indices)
            return indices
        })
        XCTAssertTrue(visibleIndices.isSuperset(of: (keys.utf16.count - suffix.utf16.count)..<keys.utf16.count))
        XCTAssertFalse(visibleIndices.contains(20))
        XCTAssertLessThanOrEqual(CTLineGetTypographicBounds(line, nil, nil, nil), 200)
    }

    func testSettingsDefaultsAndUnknownFields() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("settings.json")
        let file = SettingsFile(url: url)
        XCTAssertEqual(try file.load(), Settings())
        XCTAssertFalse(try file.load().predictAfterCommit)
        XCTAssertFalse(try file.load().incognito)
        try file.save(Settings())
        try Data(#"{"scheme":"xiaohe","fuzzy":["en-eng","z-zh","en-eng"],"future":{"语言":["日本語",null,42]}}"#.utf8)
            .write(to: url)
        var settings = try file.load()
        XCTAssertEqual(settings.scheme, "xiaohe")
        XCTAssertEqual(settings.fuzzy, ["z-zh", "en-eng"])
        XCTAssertEqual(settings.candidateSize, .medium)
        XCTAssertTrue(settings.japanese)
        XCTAssertTrue(settings.english)
        XCTAssertTrue(settings.autocorrect)
        XCTAssertFalse(settings.predictAfterCommit)
        XCTAssertFalse(settings.incognito)
        XCTAssertFalse(settings.englishMode)
        XCTAssertEqual(settings.shiftToggle, .both)
        XCTAssertTrue(settings.punctuationRepeat)
        XCTAssertEqual(settings.punctuationRepeatMS, 600)
        XCTAssertTrue(settings.pagingArrows && settings.pagingMinusEqual && settings.pagingBrackets, "旧文件没有字段时全开")
        settings.auxiliary = true
        settings.candidateSize = .extraLarge
        settings.punctuation = .alwaysFullwidth
        settings.japanese = false
        settings.english = false
        settings.autocorrect = false
        settings.predictAfterCommit = true
        settings.incognito = true
        settings.englishMode = true
        settings.shiftToggle = .right
        settings.punctuationRepeat = false
        settings.punctuationRepeatMS = 425
        settings.pagingArrows = false
        settings.pagingBrackets = false
        try file.save(settings)
        XCTAssertEqual(try file.load(), settings)
        let json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? NSDictionary)
        XCTAssertEqual(json["aux"] as? Bool, true)
        XCTAssertEqual(json["candidate_size"] as? String, "extra_large")
        XCTAssertEqual(json["punctuation"] as? String, "always_fullwidth")
        XCTAssertEqual(json["defaults_version"] as? Int, 1)
        XCTAssertEqual(json["japanese"] as? Bool, false)
        XCTAssertEqual(json["english"] as? Bool, false)
        XCTAssertEqual(json["autocorrect"] as? Bool, false)
        XCTAssertEqual(json["predict_after_commit"] as? Bool, true)
        XCTAssertEqual(json["incognito"] as? Bool, true)
        XCTAssertEqual(json["english_mode"] as? Bool, true)
        XCTAssertEqual(json["shift_toggle"] as? String, "right")
        XCTAssertEqual(json["punctuation_repeat"] as? Bool, false)
        XCTAssertEqual(json["punctuation_repeat_ms"] as? UInt64, 425)
        XCTAssertEqual(json["paging_arrows"] as? Bool, false)
        XCTAssertEqual(json["paging_minus_equal"] as? Bool, true)
        XCTAssertEqual(json["paging_brackets"] as? Bool, false)
        XCTAssertEqual(json["future"] as? NSDictionary, ["语言": ["日本語", NSNull(), 42]])
    }

    func testOldHalfwidthPunctuationFollowsTheLanguage() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("settings.json")
        let file = SettingsFile(url: url)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        // T64 removed "always_halfwidth"; the next save writes the new value.
        try Data(#"{"punctuation":"always_halfwidth","scheme":"xiaohe"}"#.utf8).write(to: url)
        var settings = try file.load()
        XCTAssertEqual(settings.punctuation, .followLanguage)
        XCTAssertEqual(settings.scheme, "xiaohe")
        try file.save(settings)
        var json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? NSDictionary)
        XCTAssertEqual(json["punctuation"] as? String, "follow_language")
        settings.punctuation = .alwaysFullwidth
        try file.save(settings)
        XCTAssertEqual(try file.load().punctuation, .alwaysFullwidth)
        json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? NSDictionary)
        XCTAssertEqual(json["punctuation"] as? String, "always_fullwidth")
        XCTAssertEqual(PunctuationMode.allCases.map(\.title), ["跟着语言", "总是全角"])
        try Data(#"{"punctuation":"sometimes"}"#.utf8).write(to: url)
        XCTAssertThrowsError(try file.load())
    }

    /// T78: the default is following the language again. Saves write every
    /// field, so always_fullwidth in a file from before `defaults_version` is
    /// the old default, not a choice.
    func testOldDefaultPunctuationFollowsTheLanguageUntilChosenAgain() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appendingPathComponent("settings.json")
        let file = SettingsFile(url: url)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        XCTAssertEqual(Settings().punctuation, .followLanguage)
        for (json, expected) in [
            (#"{"scheme":"xiaohe"}"#, PunctuationMode.followLanguage),
            (#"{"scheme":"xiaohe","punctuation":"follow_language"}"#, .followLanguage),
            (#"{"scheme":"xiaohe","punctuation":"always_fullwidth"}"#, .followLanguage),
            (#"{"scheme":"xiaohe","punctuation":"always_fullwidth","defaults_version":0}"#, .followLanguage),
            (#"{"scheme":"xiaohe","punctuation":"always_fullwidth","defaults_version":1}"#, .alwaysFullwidth),
            (#"{"scheme":"xiaohe","punctuation":"always_fullwidth","defaults_version":2}"#, .alwaysFullwidth),
            (#"{"scheme":"xiaohe","punctuation":"follow_language","defaults_version":1}"#, .followLanguage),
        ] {
            try Data(json.utf8).write(to: url)
            for _ in 0..<2 {
                let settings = try file.load()
                XCTAssertEqual(settings.punctuation, expected, json)
                XCTAssertEqual(settings.scheme, "xiaohe", json)
            }
            XCTAssertEqual(try Data(contentsOf: url), Data(json.utf8), "读取不改写文件")
        }

        // Writing a field outside `Settings`, such as the guide hint, says
        // nothing about the punctuation; saving the settings does.
        try Data(#"{"punctuation":"always_fullwidth"}"#.utf8).write(to: url)
        try file.setExtraField("guide_hint_shown", true)
        XCTAssertEqual(try file.load().punctuation, .followLanguage)
        var settings = try file.load()
        settings.autocorrect = false
        try file.save(settings)
        XCTAssertEqual(try file.load().punctuation, .followLanguage)
        settings.punctuation = .alwaysFullwidth
        try file.save(settings)
        XCTAssertEqual(try file.load().punctuation, .alwaysFullwidth, "再选一次就记住")
        settings = try file.load()
        settings.autocorrect = true
        try file.save(settings)
        XCTAssertEqual(try file.load().punctuation, .alwaysFullwidth)
    }

    func testMalformedSettingsAreReported() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let url = directory.appendingPathComponent("settings.json")
        let file = SettingsFile(url: url)
        let bad = Data(#"{"fuzzy":["not-a-group"]}"#.utf8)
        try bad.write(to: url)
        XCTAssertThrowsError(try file.load())
        XCTAssertEqual(try Data(contentsOf: url), bad)
        var settings = Settings()
        settings.scheme = "not-a-scheme"
        XCTAssertThrowsError(try Engine(settings: settings))
    }

    func testSchemeCatalogUsesCoreValidator() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let catalog = try Scheme.catalog(at: root.appendingPathComponent("data/shuangpin_schemes.json"))
        XCTAssertEqual(Array(catalog.prefix(3).map(\.id)), ["quanpin", "xiaohe", "weiruan"])
        XCTAssertTrue(catalog.contains { $0.id == "ziranma" })
    }

    func testCandidateDisplayAndPagingWithFixture() throws {
        let engine = try fixture()
        let session = try engine.makeSession()
        let japanese = try type("nihongo", using: session)
        let candidate = try XCTUnwrap(japanese.candidates.first { $0.text == "日本語" })
        XCTAssertTrue(candidate.needsKanaNote)
        XCTAssertEqual(candidate.note, "にほんご")
        XCTAssertEqual(japanese.candidates.first { $0.text == "にほんご" }?.note, "")
        XCTAssertEqual(japanese.page.label, "1")
        let second = try session.key(Key(.right))
        XCTAssertEqual(second.page.label, "2")
        XCTAssertTrue(second.page.hasPrevious)
        if let chosen = second.candidates.firstIndex(where: { $0.coveredKeys == second.remaining.utf8.count }) {
            let committed = try session.select(chosen, context: InputContext())
            XCTAssertEqual(committed.commit, second.candidates[chosen].text)
            XCTAssertFalse(committed.isActive)
        } else {
            let candidate = try XCTUnwrap(second.candidates.first)
            let partial = try session.select(0, context: InputContext())
            XCTAssertTrue(partial.commit.isEmpty)
            XCTAssertFalse(partial.selected.isEmpty)
            XCTAssertEqual(partial.selected, candidate.text)
            XCTAssertLessThan(partial.remaining.utf8.count, second.remaining.utf8.count)
            let restored = try session.key(Key(.backspace))
            XCTAssertEqual(restored.selected, second.selected)
            XCTAssertEqual(restored.remaining, second.remaining)
            try session.clear()
        }
        XCTAssertFalse(try session.key(Key(.right)).handled)

        let loanword = try type("arubaito", using: session)
        XCTAssertEqual(loanword.candidates.first { $0.text == "アルバイト" }?.note, "〔德〕Arbeit")
        let original = try XCTUnwrap(loanword.candidates.first { $0.text == "Arbeit" })
        XCTAssertEqual(original.annotation, "〔德〕Arbeit")
        XCTAssertEqual(original.note, "〔德〕")
        try session.clear()
        let chinese = try type("zhongguo", using: session)
        XCTAssertEqual(chinese.displayReading, "zhong guo")
        XCTAssertEqual(chinese.candidates.first?.note, "")
        XCTAssertEqual(try session.key(Key(character: " ")).commit, "中国")
    }

    /// M34: each switch reaches the engine on its own, and nothing pages while
    /// idle. PageUp and PageDown always page during composition.
    func testPagingSettingsReachTheSession() throws {
        let engine = try fixture()
        let session = try engine.makeSession()
        for mask in 0..<8 {
            var settings = Settings()
            settings.pagingArrows = mask & 1 != 0
            settings.pagingMinusEqual = mask & 2 != 0
            settings.pagingBrackets = mask & 4 != 0
            try engine.update(settings)
            let groups: [(on: Bool, previous: Key, next: Key)] = [
                (true, Key(.pageUp), Key(.pageDown)),
                (settings.pagingArrows, Key(.left), Key(.right)),
                (settings.pagingMinusEqual, Key(character: "-"), Key(character: "=")),
                (settings.pagingBrackets, Key(character: "<", modifiers: .shift), Key(character: ">", modifiers: .shift)),
            ]
            for key in groups.flatMap({ [$0.previous, $0.next] }) {
                XCTAssertNil(try session.pagingDirection(for: key, hostHasPrevious: true))
            }
            let composing = try type("nihongo", using: session)
            for group in groups {
                XCTAssertEqual(try session.pagingDirection(for: group.previous, hostHasPrevious: true),
                               group.on ? .previous : nil, "\(mask) \(group.previous)")
                XCTAssertEqual(try session.pagingDirection(for: group.next, hostHasPrevious: true),
                               group.on ? .next : nil, "\(mask) \(group.next)")
            }
            XCTAssertNil(try session.pagingDirection(for: Key(character: "-"), hostHasPrevious: false), "第一页的减号是长音")
            let after = try session.refresh(context: InputContext())
            XCTAssertEqual(after.remaining, "nihongo", "查询不改组字状态")
            XCTAssertEqual(after.candidates, composing.candidates)
            XCTAssertEqual(after.page, composing.page)
            try session.clear()
        }
    }

    func testRefreshMouseSelectionAndOriginalKeys() throws {
        let engine = try fixture()
        var settings = Settings()
        settings.scheme = "xiaohe"
        try engine.update(settings)
        let session = try engine.makeSession()
        let context = InputContext()
        let initial = try type("xnhe", using: session)
        let first = try XCTUnwrap(initial.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
        let partial = try session.select(first, context: context)
        XCTAssertEqual(partial.selected, "小")
        XCTAssertEqual(partial.remaining, "he")
        let restored = try session.refresh(context: context)
        XCTAssertEqual(restored.selected, "")
        XCTAssertEqual(restored.remaining, "xnhe")
        XCTAssertEqual(try session.key(Key(.enter)).commit, "xnhe")

        // The fixture contains the Japanese lane for "ku". The complete
        // dictionary adds the Japanese mixed-reading candidates for "xnku".
        try engine.update(Settings())
        var filtered = try type("ku", using: session)
        for _ in 0..<3 where filtered.forcedLanguage != .japanese {
            filtered = try session.key(Key(.tab))
        }
        XCTAssertEqual(filtered.forcedLanguage, .japanese)
        XCTAssertEqual(filtered.forcedLanguage.forcedTitle, "只看日语")
        XCTAssertEqual(filtered.displayReading, "ku")
        XCTAssertFalse(filtered.candidates.isEmpty)
        XCTAssertTrue(filtered.candidates.allSatisfy { $0.language == .japanese })
        XCTAssertEqual(try session.key(Key(.backspace)).forcedLanguage, .auto)
        XCTAssertFalse(try session.key(Key(.escape)).isActive)
    }

    func testMissingDictionariesAndPunctuationToggle() throws {
        let engine = try Engine()
        XCTAssertThrowsError(try engine.attachDictionaries(at: URL(fileURLWithPath: "/nonexistent/fusion-ime")))
        let session = try engine.makeSession()
        let raw = try type("Xnhe", using: session)
        XCTAssertEqual(raw.candidates.map(\.text), ["Xnhe"])
        XCTAssertNil(raw.page.label)
        XCTAssertEqual(try session.key(Key(.enter)).commit, "Xnhe")
        let context = InputContext(before: "你好")
        XCTAssertEqual(try session.key(Key(character: ","), context: context).commit, "，")
        // Following the language is the default (T78); Ctrl+. toggles it with
        // always fullwidth (T64).
        XCTAssertEqual(try session.key(Key(character: "a")).punctuation, .followLanguage)
        try session.clear()
        let afterEnglish = InputContext(before: "hello")
        XCTAssertFalse(try session.key(Key(character: ","), context: afterEnglish).handled, "宿主自己打出半角")
        XCTAssertEqual(try session.key(Key(character: ".", modifiers: .control)).punctuation, .alwaysFullwidth)
        XCTAssertEqual(try session.key(Key(character: ".", modifiers: [.control, .repeating])).punctuation, .alwaysFullwidth)
        XCTAssertEqual(try session.key(Key(character: ","), context: afterEnglish).commit, "，")
        XCTAssertEqual(try session.key(Key(character: ","), context: InputContext(before: "3")).commit, "，")
        XCTAssertEqual(try session.key(Key(character: ".", modifiers: .control)).punctuation, .followLanguage)
        var fullwidth = Settings()
        fullwidth.punctuation = .alwaysFullwidth
        XCTAssertEqual(try Engine(settings: fullwidth).makeSession().key(Key(character: "a")).punctuation,
                       .alwaysFullwidth)
    }

    /// T78: marks after Japanese are the Chinese ones, in both modes.
    func testPunctuationAfterJapaneseIsChinese() throws {
        for mode in PunctuationMode.allCases {
            var settings = Settings()
            settings.punctuation = mode
            let session = try Engine(settings: settings).makeSession()
            for before in ["です", "東京", "りんご、", "「本」"] {
                let marks: [(Unicode.Scalar, String)] = [
                    ("[", "【"), ("]", "】"), (",", "，"), (".", "。"), ("?", "？"), ("\\", "、"), ("~", "～"),
                ]
                for (key, mark) in marks {
                    XCTAssertEqual(try session.key(Key(character: key), context: InputContext(before: before)).commit,
                                   mark, "\(mode) \(before) \(key)")
                }
            }
        }
    }

    func testPanelPlacementFollowsLayoutWidthHoldsAnchorAndFitsSecondaryDisplay() {
        var placement = CandidatePlacement()
        let screen = CGRect(x: -1000, y: 40, width: 1000, height: 800)
        let caret = CGRect(x: -250, y: 55, width: 1, height: 14)
        let first = placement.frame(caret: caret, screen: screen, requested: CGSize(width: 200, height: 50))
        XCTAssertEqual(first.minX, -250)
        XCTAssertGreaterThan(first.minY, caret.maxY)
        let larger = placement.frame(caret: caret, screen: screen, requested: CGSize(width: 450, height: 50))
        XCTAssertEqual(larger.minX, -450)
        XCTAssertEqual(placement.retainedWidth(on: screen), 450)
        // The layout applies M17's hysteresis; placement takes its width as is
        // and keeps the anchor and the left edge where they were.
        var moved = caret
        moved.origin.x -= 10
        let narrower = placement.frame(caret: moved, screen: screen, requested: CGSize(width: 100, height: 50))
        XCTAssertEqual(narrower, CGRect(x: -450, y: larger.minY, width: 100, height: 50))
        XCTAssertEqual(placement.retainedWidth(on: screen), 100)
        let otherScreen = CGRect(x: 0, y: -150, width: 1440, height: 700)
        let newCaret = CGRect(x: 150, y: 300, width: 1, height: 14)
        let other = placement.frame(caret: newCaret, screen: otherScreen, requested: CGSize(width: 100, height: 50))
        XCTAssertTrue(otherScreen.contains(other))
        XCTAssertEqual(other.minX, 150)
        XCTAssertLessThan(other.maxY, newCaret.minY)
    }

    func testTwoLinesFollowTheSettingsNotThePage() {
        // M18b (same as T55b): notes can appear only with Japanese or shape codes on.
        for japanese in [true, false] {
            for shapes in [true, false] {
                var settings = Settings()
                settings.japanese = japanese
                settings.auxiliary = true
                settings.showShapeCodes = shapes
                XCTAssertEqual(settings.candidateNotesPossible, japanese || shapes, "日语 \(japanese) 形码 \(shapes)")
                settings.auxiliary = false
                XCTAssertEqual(settings.candidateNotesPossible, japanese, "形码要先开辅助码")
            }
        }

        let plain = widthComposition([("山手", ""), ("山", ""), ("删", "")])
        let noted = widthComposition([("日本語", "にほんご"), ("你好", "")])
        for size in CandidateSize.allCases {
            let empty = CandidateRenderer.layout(plain, size: size, maxWidth: 1440, notesPossible: true)
            let full = CandidateRenderer.layout(noted, size: size, maxWidth: 1440, notesPossible: true)
            let single = CandidateRenderer.layout(plain, size: size, maxWidth: 1440, notesPossible: false)
            XCTAssertTrue(empty.twoLines, "\(size): two lines from the first key, empty without notes")
            XCTAssertEqual(empty.size.height, full.size.height, "\(size): the height does not depend on the page")
            XCTAssertTrue(empty.cells.allSatisfy { $0.visibleNote == nil })
            XCTAssertFalse(single.twoLines, "\(size): no notes possible, one line")
            XCTAssertEqual(single.size.height, ceil(65 * size.pointSize / 18), "\(size): one line is unchanged")
            // A page that has notes anyway still shows them.
            XCTAssertTrue(CandidateRenderer.layout(noted, size: size, maxWidth: 1440, notesPossible: false).twoLines)
            // Predictions keep M18's rule: two lines only when the page has notes.
            XCTAssertFalse(CandidateRenderer.layout(prediction(plain), size: size, maxWidth: 1440, notesPossible: true).twoLines)
            XCTAssertTrue(CandidateRenderer.layout(prediction(noted), size: size, maxWidth: 1440, notesPossible: true).twoLines)
        }
    }

    func testNotesAreAboutSixTenthsTightUnderTheCandidateAndNeverTooSmall() {
        XCTAssertEqual(CandidateRenderer.noteSize(.small), CandidateRenderer.minimumNoteSize, "small size uses the floor")
        XCTAssertEqual(CandidateRenderer.noteSize(.medium), 11)
        let noted = widthComposition([("日本語", "にほんご"), ("你好", "")])
        for size in CandidateSize.allCases {
            let note = CandidateRenderer.noteSize(size)
            XCTAssertGreaterThanOrEqual(note, 10, "\(size)")
            if size != .small {
                XCTAssertEqual(note / size.pointSize, 0.6, accuracy: 0.02, "\(size)")
            }
            let s = size.pointSize / 18
            let layout = CandidateRenderer.layout(noted, size: size, maxWidth: 1440, notesPossible: true)
            let cell = layout.cells[0].frame
            // The candidate's em box keeps its one-line place; the note's em box
            // sits 1.5·scale under it with the one-line padding below.
            let candidateBottom = cell.maxY - 17 * s - size.pointSize / 2
            let noteTop = cell.minY + layout.noteCenter + note / 2
            XCTAssertEqual(candidateBottom - noteTop, 1.5 * s, accuracy: 0.001, "\(size)")
            XCTAssertGreaterThanOrEqual(candidateBottom - noteTop, 1)
            XCTAssertLessThanOrEqual(candidateBottom - noteTop, 2)
            XCTAssertEqual(cell.minY + layout.noteCenter - note / 2 - cell.minY, 8 * s, accuracy: 0.001,
                           "\(size): the highlight keeps the one-line padding under the note")
            // M18 used a 13·scale note and an 80·scale window. The floor makes
            // the small size's note bigger than before, so only it may grow.
            if size != .small {
                XCTAssertLessThan(layout.size.height, ceil(80 * s), "\(size)")
            }
        }
    }

    func testCandidateWidthWidensAtOnceShrinksOnlyWhenClearlyNarrower() {
        XCTAssertEqual(CandidateWidth.resolve(needed: 300, current: 0), 300, "first frame uses what it needs")
        XCTAssertEqual(CandidateWidth.resolve(needed: 500, current: 300), 500, "wider content widens at once")
        XCTAssertEqual(CandidateWidth.resolve(needed: 400, current: 500), 500, "80% keeps the width")
        XCTAssertEqual(CandidateWidth.resolve(needed: 375, current: 500), 500, "exactly 75% keeps the width")
        XCTAssertEqual(CandidateWidth.resolve(needed: 374, current: 500), 374, "below 75% shrinks to the need")
        // Needs wobbling around the threshold never make the window jump.
        var current: CGFloat = 0
        var shown: [CGFloat] = []
        for needed: CGFloat in [500, 380, 420, 390, 500, 376, 499] {
            current = CandidateWidth.resolve(needed: needed, current: current)
            shown.append(current)
        }
        XCTAssertEqual(shown, Array(repeating: 500, count: 7))
    }

    func testCandidateWindowShrinksAfterLongCandidatesAndKeepsSubpageWidth() {
        // Xiaohe `uju` with the full dictionary: nine candidates, several with notes.
        let long = widthComposition([("繕う", ""), ("would you", ""), ("善う", ""), ("憂受", "うじゅ"),
                                     ("ウジュー", "would you"), ("烏洲", "うじゅう"), ("鵜重", "うじゅう"),
                                     ("ウジュン・パンダン", ""), ("烏樹林", "うじゅりん")])
        let short = widthComposition([("山手", ""), ("山", ""), ("删", ""), ("闪", "")])
        let fresh = CandidateRenderer.layout(short, size: .medium, maxWidth: 1440)
        let wide = CandidateRenderer.layout(long, size: .medium, maxWidth: 1440, retainedWidth: fresh.size.width)
        XCTAssertGreaterThan(wide.size.width, fresh.size.width, "long candidates widen the window at once")
        XCTAssertLessThan(fresh.size.width, wide.size.width * CandidateWidth.shrinkRatio)
        let after = CandidateRenderer.layout(short, size: .medium, maxWidth: 1440, retainedWidth: wide.size.width)
        XCTAssertEqual(after.size.width, fresh.size.width, "short candidates bring it back to its own width")
        XCTAssertLessThanOrEqual(after.cells.last?.frame.maxX ?? .infinity, after.size.width)

        // A slightly narrower need keeps the current width.
        let held = CandidateRenderer.layout(short, size: .medium, maxWidth: 1440,
                                            retainedWidth: ceil(fresh.size.width / 0.8))
        XCTAssertEqual(held.size.width, ceil(fresh.size.width / 0.8))

        // Display subpages of one page keep the first subpage's width even when
        // the last one needs much less.
        let first = CandidateRenderer.layout(long, size: .medium, maxWidth: 420)
        XCTAssertGreaterThan(first.subpageCount, 1)
        for subpage in 1..<first.subpageCount {
            let page = CandidateRenderer.layout(long, size: .medium, maxWidth: 420,
                                                retainedWidth: first.size.width, subpage: subpage)
            XCTAssertEqual(page.size.width, first.size.width, "subpage \(subpage)")
        }
    }

    func testOrdinaryChineseTypingNeverShrinksTheWindowOrChangesItsHeight() throws {
        let engine = try fixture()
        for japanese in [true, false] {
            for (scheme, keys) in [("quanpin", "nihaoshijie"), ("quanpin", "zhongguoren"), ("xiaohe", "nihcuijp"),
                                   ("xiaohe", "xnhe")] {
                var settings = Settings()
                settings.scheme = scheme
                settings.japanese = japanese
                try engine.update(settings)
                let session = try engine.makeSession()
                var current: CGFloat = 0
                var heights: Set<CGFloat> = []
                for (index, scalar) in keys.unicodeScalars.enumerated() {
                    let composition = try session.key(Key(character: scalar))
                    let layout = CandidateRenderer.layout(composition, size: .medium, maxWidth: 1440, retainedWidth: current,
                                                          notesPossible: settings.candidateNotesPossible)
                    XCTAssertGreaterThanOrEqual(layout.size.width, current, "\(scheme) \(keys.prefix(index + 1))")
                    XCTAssertEqual(layout.twoLines, japanese, "\(scheme) \(keys.prefix(index + 1)) 日语 \(japanese)")
                    current = layout.size.width
                    heights.insert(layout.size.height)
                }
                XCTAssertEqual(heights.count, 1, "\(scheme) \(keys) 日语 \(japanese): the height never changes")
            }
        }
    }

    private func prediction(_ composition: Composition) -> Composition {
        Composition(handled: true, commit: "", selected: "", remaining: "", candidates: composition.candidates,
                    page: composition.page, forcedLanguage: .auto, punctuation: Settings().punctuation,
                    isPredicting: true, isCompositionFull: false)
    }

    private func widthComposition(_ items: [(String, String)]) -> Composition {
        let candidates = items.map { text, note in
            Candidate(text: text, reading: "", annotation: "", language: note.isEmpty ? .chinese : .japanese,
                      needsKanaNote: false, coveredKeys: 3, note: note, predicted: false)
        }
        return Composition(handled: true, commit: "", selected: "", remaining: "uju", candidates: candidates,
                           page: CandidatePage(index: 0, hasPrevious: false, hasNext: false), forcedLanguage: .auto,
                           punctuation: Settings().punctuation, isPredicting: false, isCompositionFull: false)
    }

    func testEnglishModeCommitsOriginalKeysAndPassesThrough() throws {
        let engine = try fixture()
        var settings = Settings()
        settings.scheme = "xiaohe"
        try engine.update(settings)
        let session = try engine.makeSession()
        _ = try type("XnHe", using: session)
        XCTAssertEqual(try session.setEnglishMode(true).commit, "XnHe")
        _ = try session.setEnglishMode(false)
        let composition = try type("xnhe", using: session)
        let index = try XCTUnwrap(composition.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
        XCTAssertEqual(try session.select(index, context: InputContext()).selected, "小")
        let enabled = try session.setEnglishMode(true)
        XCTAssertEqual(enabled.commit, "xnhe")
        XCTAssertFalse(enabled.isActive)
        try session.clear()
        XCTAssertTrue(session.englishMode)
        for key in [Key(character: "a"), Key(character: ","), Key(character: ".", modifiers: .control), Key(.tab)] {
            XCTAssertFalse(try session.key(key).handled)
        }
        XCTAssertFalse(try session.setEnglishMode(false).isActive)
        XCTAssertTrue(try session.key(Key(character: "a")).handled)
    }

    func testLanguageAndAutocorrectSettingsRefreshTheActiveSession() throws {
        let engine = try fixture()
        let session = try engine.makeSession()
        let context = InputContext()
        var settings = Settings()
        XCTAssertTrue(try type("nihongo", using: session).candidates.contains { $0.language == .japanese })
        var japanese = try session.key(Key(.tab))
        for _ in 0..<2 where japanese.forcedLanguage != .japanese {
            japanese = try session.key(Key(.tab))
        }
        XCTAssertEqual(japanese.forcedLanguage, .japanese)
        settings.japanese = false
        try engine.update(settings)
        let refreshed = try session.refresh(context: context)
        XCTAssertEqual(refreshed.remaining, "nihongo")
        XCTAssertEqual(refreshed.forcedLanguage, .auto)
        XCTAssertTrue(refreshed.candidates.allSatisfy { $0.language != .japanese })
        try session.clear()

        _ = try type("ku", using: session)
        var tabLanguages: [Language] = []
        for _ in 0..<3 {
            let tab = try session.key(Key(.tab))
            XCTAssertTrue(tab.handled)
            tabLanguages.append(tab.forcedLanguage)
            XCTAssertTrue(tab.candidates.allSatisfy { $0.language != .japanese })
        }
        XCTAssertEqual(Set(tabLanguages), [.chinese, .english])
        try session.clear()
        XCTAssertTrue(try type("like", using: session).candidates.contains { $0.language == .english })
        settings.english = false
        try engine.update(settings)
        XCTAssertTrue(try session.refresh(context: context).candidates.allSatisfy { $0.language != .english })
        XCTAssertFalse(try session.key(Key(.tab)).handled)

        try session.clear()
        XCTAssertEqual(try type("zhognguo", using: session).displayReading, "zhong guo")
        settings.autocorrect = false
        try engine.update(settings)
        let uncorrected = try session.refresh(context: context)
        XCTAssertEqual(uncorrected.remaining, "zhognguo")
        XCTAssertNotEqual(uncorrected.displayReading, "zhong guo")
    }

    func testDisabledLanguageFilesAreSkippedAndLoadedOnDemand() throws {
        let source = try fixtureDirectory()
        let manager = FileManager.default
        let directory = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? manager.removeItem(at: directory) }
        let files = ["zh_lexicon.dict", "ja_lexicon.dict", "en_words.dict"]
        for name in files {
            try manager.copyItem(at: source.appendingPathComponent(name), to: directory.appendingPathComponent(name))
        }
        let engine = try Engine()
        try engine.attachDictionaries(at: directory)
        var disabled = Settings()
        disabled.japanese = false
        disabled.english = false
        try engine.update(disabled)
        // Replace the files, leaving any earlier read-only mapping untouched.
        for name in files.dropFirst() {
            try Data("invalid dictionary".utf8).write(to: directory.appendingPathComponent(name), options: .atomic)
        }
        try engine.attachDictionaries(at: directory)
        let session = try engine.makeSession()
        for (name, language) in zip(files.dropFirst(), [Language.japanese, .english]) {
            var enabled = disabled
            enabled.japanese = language == .japanese
            enabled.english = language == .english
            XCTAssertThrowsError(try engine.update(enabled))
            try manager.removeItem(at: directory.appendingPathComponent(name))
            try manager.copyItem(at: source.appendingPathComponent(name), to: directory.appendingPathComponent(name))
            try engine.update(enabled)
            let result = try type(language == .japanese ? "nihongo" : "like", using: session)
            XCTAssertTrue(result.candidates.contains { $0.language == language })
            try engine.update(disabled)
            try session.clear()
        }
    }

    func testDisplayedCandidatePunctuationKeepsRawTailAndCompositionKeys() throws {
        let engine = try fixture()
        var settings = Settings()
        settings.scheme = "xiaohe"
        try engine.update(settings)
        let session = try engine.makeSession()
        for (before, key, expected) in [("です", ",", "，"), ("I love ", ",", ","), ("他说“hi", "\"", "”")] {
            let composition = try type("xnhe", using: session)
            let index = try XCTUnwrap(composition.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
            XCTAssertGreaterThan(index, 0)
            let scalar = try XCTUnwrap(key.unicodeScalars.first)
            let edit = try session.punctuation(Key(character: scalar), context: InputContext(before: before),
                                               repeatMode: .track, displayedFirst: (index, composition))
            XCTAssertEqual(edit.composition.commit, "小he" + expected)
            XCTAssertEqual(edit.suffix, expected)
            XCTAssertFalse(edit.composition.isActive)
        }

        settings.scheme = "weiruan"
        try engine.update(settings)
        let microsoft = try type("nihongo", using: session)
        XCTAssertGreaterThan(microsoft.candidates.count, 1)
        let semicolon = try session.punctuation(Key(character: ";"), context: InputContext(),
                                                repeatMode: .track, displayedFirst: (1, microsoft))
        XCTAssertTrue(semicolon.composition.commit.isEmpty)
        XCTAssertEqual(semicolon.composition.remaining, "nihongo;")
    }

    func testAfterCommitPredictionAndNumberChain() throws {
        let engine = try fixture()
        let session = try engine.makeSession()
        var settings = Settings()
        let learning = InputContext(before: "", allowLearning: true)

        _ = try type("women", using: session, context: learning)
        let disabled = try session.key(Key(character: " "), context: learning)
        XCTAssertEqual(disabled.commit, "我们")
        XCTAssertFalse(disabled.isPredicting)
        XCTAssertTrue(disabled.candidates.isEmpty)
        XCTAssertFalse(try session.key(Key(character: "1"), context: learning).handled)
        XCTAssertFalse(try session.key(Key(character: " "), context: learning).handled)

        settings.predictAfterCommit = true
        try engine.update(settings)
        _ = try type("women", using: session, context: learning)
        let women = try session.key(Key(character: " "), context: learning)
        XCTAssertEqual(women.commit, "我们")
        XCTAssertTrue(women.isPredicting)
        XCTAssertFalse(women.isActive)
        XCTAssertTrue(women.candidates.prefix(5).contains { $0.text == "的" })
        XCTAssertNil(women.page.label)
        XCTAssertLessThanOrEqual(women.candidates.count, 9)

        try session.clear()
        _ = try type("zhongguo", using: session, context: learning)
        let china = try session.key(Key(character: " "), context: learning)
        XCTAssertEqual(china.commit, "中国")
        XCTAssertTrue(china.isPredicting)
        let people = try session.key(Key(character: "1"), context: InputContext(before: "中国", allowLearning: true))
        XCTAssertEqual(people.commit, "人民")
        XCTAssertTrue(people.isPredicting)
        let life = try session.key(Key(character: "1"), context: InputContext(before: "中国人民", allowLearning: true))
        XCTAssertEqual(life.commit, "生活")
        XCTAssertFalse(life.isPredicting)
    }

    func testPredictionDismissalAndPassthrough() throws {
        let engine = try fixture()
        var settings = Settings()
        settings.predictAfterCommit = true
        try engine.update(settings)
        let session = try engine.makeSession()
        let empty = InputContext(before: "", allowLearning: true)
        let preceding = InputContext(before: "我们", allowLearning: true)
        func startPrediction() throws {
            try session.clear()
            _ = try type("women", using: session, context: empty)
            XCTAssertTrue(try session.key(Key(character: " "), context: empty).isPredicting)
        }

        for key in [Key(character: " "), Key(character: "0"), Key(character: "9"),
                    Key(.enter), Key(.tab), Key(.backspace), Key(.left), Key(.right),
                    Key(.up), Key(.down), Key(.pageUp), Key(.pageDown),
                    Key(character: ".", modifiers: .control), Key(character: "v", modifiers: .command),
                    Key(character: "a", modifiers: .option), Key(.left, modifiers: .shift)] {
            try startPrediction()
            let view = try session.key(key, context: preceding)
            XCTAssertFalse(view.handled, "\(key)")
            XCTAssertFalse(view.isPredicting, "\(key)")
            XCTAssertTrue(view.commit.isEmpty)
            XCTAssertTrue(view.candidates.isEmpty)
        }

        try startPrediction()
        let escape = try session.key(Key(.escape), context: preceding)
        XCTAssertTrue(escape.handled)
        XCTAssertFalse(escape.isPredicting)
        XCTAssertTrue(escape.commit.isEmpty)
        try startPrediction()
        let letter = try session.key(Key(character: "n"), context: preceding)
        XCTAssertTrue(letter.handled)
        XCTAssertFalse(letter.isPredicting)
        XCTAssertEqual(letter.remaining, "n")

        try startPrediction()
        let period = try session.punctuation(Key(character: "."), context: preceding, repeatMode: .track)
        XCTAssertEqual(period.composition.commit, "。")
        XCTAssertFalse(period.composition.isPredicting)

        try startPrediction()
        settings.predictAfterCommit = false
        try engine.update(settings)
        let refreshed = try session.refresh(context: preceding)
        XCTAssertFalse(refreshed.isPredicting)
        XCTAssertTrue(refreshed.candidates.isEmpty)
        XCTAssertFalse(try session.key(Key(character: "1"), context: preceding).handled)
    }

    private func fixtureDirectory() throws -> URL {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"],
                                 "Generate the session test dictionaries using scripts/check.sh")
        return URL(fileURLWithPath: path, isDirectory: true)
    }

    private func fixture() throws -> Engine {
        let engine = try Engine()
        try engine.attachDictionaries(at: fixtureDirectory())
        return engine
    }

    private func type(_ keys: String, using session: Session, context: InputContext = InputContext()) throws -> Composition {
        var result: Composition?
        for scalar in keys.unicodeScalars {
            result = try session.key(Key(character: scalar), context: context)
            XCTAssertEqual(result?.handled, true)
        }
        return try XCTUnwrap(result)
    }
}
