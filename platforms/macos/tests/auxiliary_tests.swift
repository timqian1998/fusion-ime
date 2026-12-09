import AppKit
import CFusionIME
import CoreFoundation
import CoreText
import XCTest
@testable import FusionKit
@testable import FusionInputMethod

final class AuxiliaryTests: XCTestCase {
    func testLegacySettingsAndSchemeRoundTrip() throws {
        try withScratch { scratch, _ in
            let url = scratch.appendingPathComponent("settings.json")
            let file = SettingsFile(url: url)
            for enabled in [true, false] {
                try Data("""
                {"aux":\(enabled),"future":{"值":42}}
                """.utf8).write(to: url)
                var settings = try file.load()
                XCTAssertEqual(settings.auxiliary, enabled)
                XCTAssertEqual(settings.auxiliaryScheme, .radical)
                XCTAssertFalse(settings.showShapeCodes)
                for (scheme, show) in [(AuxiliaryScheme.xiaohe, true), (.radical, false)] {
                    settings.auxiliaryScheme = scheme
                    settings.showShapeCodes = show
                    try file.save(settings)
                    XCTAssertEqual(try file.load(), settings)
                    let json = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? NSDictionary)
                    XCTAssertEqual(json["aux_scheme"] as? String, scheme.rawValue)
                    XCTAssertEqual(json["show_shape_codes"] as? Bool, show)
                    XCTAssertEqual(json["future"] as? NSDictionary, ["值": 42])
                }
            }
        }
    }

    func testAuxiliarySettingsBits() throws {
        var settings = Settings()
        let base = try settings.withABI { $0.pointee.pinyin_flags }
        let enabled = UInt32(fusion_swift_enable_auxiliary)
        let xiaohe = UInt32(fusion_swift_auxiliary_xiaohe)
        let show = UInt32(fusion_swift_show_shape_codes)
        XCTAssertEqual(base & (enabled | xiaohe | show), 0)
        settings.auxiliaryScheme = .xiaohe
        settings.showShapeCodes = true
        XCTAssertEqual(try settings.withABI { $0.pointee.pinyin_flags }, base)
        settings.auxiliary = true
        XCTAssertEqual(try settings.withABI { $0.pointee.pinyin_flags }, base | enabled | xiaohe | show)
        settings.auxiliaryScheme = .radical
        XCTAssertEqual(try settings.withABI { $0.pointee.pinyin_flags }, base | enabled | show)
        settings.showShapeCodes = false
        XCTAssertEqual(try settings.withABI { $0.pointee.pinyin_flags }, base | enabled)
    }

    func testShapeNotesPreserveKanaLoanwordAndMultiCharacterNotes() throws {
        try withScratch { _, dictionary in
            var settings = Settings()
            settings.auxiliary = true
            let engine = try Engine(settings: settings)
            try engine.attachDictionaries(at: dictionary)
            let session = try engine.makeSession()
            let context = InputContext(before: "")
            let cases = [
                ("wo", "我", ""), ("nihongo", "日本語", "にほんご"), ("nihongo", "にほんご", ""),
                ("arubaito", "アルバイト", "〔德〕Arbeit"), ("arubaito", "Arbeit", "〔德〕"),
                ("camera", "カメラ", "camera"), ("zhongguo", "中国", ""),
            ]
            for (keys, text, originalNote) in cases {
                try session.clear()
                let snapshots = try keys.unicodeScalars.map { try session.key(Key(character: $0), context: context) }
                let original = try XCTUnwrap(snapshots.last)
                XCTAssertEqual(original.candidates.first { $0.text == text }?.note, originalNote, keys)

                settings.showShapeCodes = true
                try engine.update(settings)
                let enabled = try session.refresh(context: context)
                XCTAssertEqual(enabled.candidates.first { $0.text == text }?.note, text == "我" ? "g" : originalNote, keys)

                settings.auxiliary = false
                try engine.update(settings)
                XCTAssertEqual(try session.refresh(context: context).candidates.first { $0.text == text }?.note, originalNote, keys)

                settings.auxiliary = true
                settings.showShapeCodes = false
                try engine.update(settings)
                XCTAssertEqual(try session.refresh(context: context).candidates, original.candidates, keys)
            }
        }
    }

    func testShapeNoteGoesUnderTheCandidateAndKeepsTheCandidateWhole() throws {
        try withScratch { scratch, dictionary in
            var settings = Settings()
            settings.auxiliary = true
            settings.auxiliaryScheme = .xiaohe
            settings.showShapeCodes = true
            let engine = try Engine(settings: settings)
            try engine.attachDictionaries(at: dictionary)
            let source = scratch.appendingPathComponent("sample")
            try Data((Diagnostics.sampleAuxiliaryTable() + "我\tjk\n我\tqx\n我\tzz\n").utf8).write(to: source)
            XCTAssertNil(try engine.importAuxiliary(from: source, to: scratch.appendingPathComponent("aux_xiaohe.tsv")).error)
            let session = try engine.makeSession()
            _ = try session.key(Key(character: "w"))
            let shown = try session.key(Key(character: "o"))
            let candidate = try XCTUnwrap(shown.candidates.first)
            XCTAssertEqual(candidate.text, "我")
            XCTAssertEqual(candidate.note, "jk/qx/zz")
            settings.showShapeCodes = false
            try engine.update(settings)
            let hidden = try session.refresh(context: InputContext())

            // M18: the shape code moves to a second line under the candidate,
            // left-aligned with it, and the cell is as wide as the wider line.
            let wide = CandidateRenderer.layout(shown, size: .medium, maxWidth: 1024)
            XCTAssertTrue(wide.twoLines)
            let cell = try XCTUnwrap(wide.cells.first)
            let fullNote = try XCTUnwrap(cell.visibleNote)
            XCTAssertEqual(CTLineGetStringRange(fullNote).length, candidate.note.utf16.count)
            XCTAssertLessThanOrEqual(cell.noteX, cell.textX)
            XCTAssertLessThan(cell.textX - cell.noteX, 2)
            XCTAssertLessThanOrEqual(cell.noteX + CTLineGetTypographicBounds(fullNote, nil, nil, nil),
                                     Double(cell.frame.maxX - wide.cellInset) + 0.000001)
            let plain = CandidateRenderer.layout(hidden, size: .medium, maxWidth: 1024)
            XCTAssertFalse(plain.twoLines, "a page without notes keeps one line")
            XCTAssertLessThan(plain.size.height, wide.size.height)
            // M18b: while notes are possible a page without notes keeps the
            // two-line height with the second line empty.
            let kept = CandidateRenderer.layout(hidden, size: .medium, maxWidth: 1024, notesPossible: true)
            XCTAssertTrue(kept.twoLines)
            XCTAssertEqual(kept.size.height, wide.size.height)
            XCTAssertTrue(kept.cells.allSatisfy { $0.visibleNote == nil })

            for maxWidth: CGFloat in [45, 68] {
                let narrow = CandidateRenderer.layout(shown, size: .medium, maxWidth: maxWidth)
                let cell = try XCTUnwrap(narrow.cells.first)
                XCTAssertEqual(CTLineGetStringRange(cell.text).length, candidate.text.utf16.count)
                XCTAssertLessThanOrEqual(cell.frame.maxX, narrow.size.width)
                // A note wider than the cell is cut with an ellipsis or left out;
                // it never pushes the candidate out of the window.
                if let note = cell.visibleNote {
                    XCTAssertLessThanOrEqual(cell.noteX + CTLineGetTypographicBounds(note, nil, nil, nil),
                                             Double(cell.frame.maxX) + 0.000001)
                    if CTLineGetStringRange(note).length < candidate.note.utf16.count {
                        XCTAssertEqual(glyphs(note).last, glyphs(chineseNote("…", scale: narrow.scale)).last)
                    }
                }
            }
        }
    }

    func testShortNotesShowInFullUnderTheirCandidatesAtEverySize() throws {
        let composition = shortNoteComposition()
        for size in CandidateSize.allCases {
            let layout = CandidateRenderer.layout(composition, size: size, maxWidth: 1200)
            XCTAssertTrue(layout.twoLines)
            XCTAssertEqual(layout.range, 0..<9)
            for (slot, cell) in layout.cells.enumerated() {
                let candidate = composition.candidates[slot]
                let expected = chineseNote(candidate.note, scale: layout.scale)
                let note = try XCTUnwrap(cell.visibleNote, "\(size) \(candidate.text)")
                XCTAssertEqual(glyphs(note), glyphs(expected))
                XCTAssertEqual(cell.noteX, cell.textX, accuracy: 2, "the note starts under the candidate")
                XCTAssertLessThanOrEqual(cell.noteX + CTLineGetTypographicBounds(note, nil, nil, nil),
                                         Double(cell.frame.maxX - layout.cellInset) + 0.000001)
            }
        }
    }

    func testNarrowNotesWidenTheirCellsWithoutClippingCandidateText() throws {
        // Notes wider than their candidate ("mm" under 我) widen the cell, so
        // display subpages split by the wider line and every note fits.
        for notes in [["g", "k", "x", "ab", "b", "s", "vv", "mm", "ff"],
                      ["mm", "i", "x", "ab", "b", "s", "vv", "mm", "ff"]] {
            let composition = shortNoteComposition(notes: notes)
            let maxWidth: CGFloat = 100
            let first = CandidateRenderer.layout(composition, size: .medium, maxWidth: maxWidth)
            XCTAssertGreaterThan(first.subpageCount, 1)
            var shown: [Int] = []
            for page in 0..<first.subpageCount {
                let layout = CandidateRenderer.layout(composition, size: .medium, maxWidth: maxWidth,
                                                      retainedWidth: first.size.width, subpage: page)
                XCTAssertTrue(layout.twoLines)
                XCTAssertEqual(layout.size.height, first.size.height)
                for (index, cell) in zip(layout.range, layout.cells) {
                    let candidate = composition.candidates[index]
                    XCTAssertEqual(cell.textScale, 1)
                    XCTAssertEqual(CTLineGetStringRange(cell.text).length, candidate.text.utf16.count)
                    XCTAssertLessThanOrEqual(cell.frame.maxX, layout.size.width)
                    let note = try XCTUnwrap(cell.visibleNote, "\(notes) \(candidate.text)")
                    XCTAssertEqual(glyphs(note), glyphs(chineseNote(candidate.note, scale: layout.scale)))
                    shown.append(index)
                }
            }
            XCTAssertEqual(shown, Array(0..<9))
        }
    }

    private func shortNoteComposition(notes: [String] = ["g", "k", "x", "ab", "b", "s", "vv", "mm", "ff"]) -> Composition {
        let candidates = zip(["我", "喔", "窝", "蜗", "卧", "沃", "握", "硪", "渥"], notes).map { text, note in
            Candidate(text: text, reading: "wo", annotation: "", language: .chinese,
                      needsKanaNote: false, coveredKeys: 2, note: note, predicted: false)
        }
        return Composition(handled: true, commit: "", selected: "", remaining: "wo", candidates: candidates,
                           page: CandidatePage(index: 0, hasPrevious: false, hasNext: false), forcedLanguage: .auto,
                           punctuation: Settings().punctuation, isPredicting: false, isCompositionFull: false)
    }

    private func chineseNote(_ text: String, scale: CGFloat) -> CTLine {
        let size = max(CandidateRenderer.minimumNoteSize, 11 * scale)
        let font = CTFontCreateWithName("PingFangSC-Regular" as CFString, size, nil)
        return CTLineCreateWithAttributedString(NSAttributedString(
            string: text, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font]
        ))
    }

    private func glyphs(_ line: CTLine) -> [CGGlyph] {
        (CTLineGetGlyphRuns(line) as! [CTRun]).flatMap { run in
            var glyphs = [CGGlyph](repeating: 0, count: CTRunGetGlyphCount(run))
            CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
            return glyphs
        }
    }

    func testImportReportRejectionAndEncodings() throws {
        try withScratch { scratch, dictionary in
            var settings = Settings()
            settings.auxiliary = true
            settings.auxiliaryScheme = .xiaohe
            let engine = try Engine(settings: settings)
            try engine.attachDictionaries(at: dictionary)
            let source = scratch.appendingPathComponent("sample")
            let destination = scratch.appendingPathComponent("aux_xiaohe.tsv")
            let sample = Diagnostics.sampleAuxiliaryTable()
            let gb18030 = String.Encoding(rawValue: CFStringConvertEncodingToNSStringEncoding(
                CFStringEncoding(CFStringEncodings.GB_18030_2000.rawValue)
            ))
            let utf16 = try XCTUnwrap(sample.data(using: .utf16))
            XCTAssertTrue(utf16.starts(with: [0xff, 0xfe]) || utf16.starts(with: [0xfe, 0xff]))
            for bytes in [Data(sample.utf8), utf16, try XCTUnwrap(sample.data(using: gb18030))] {
                try bytes.write(to: source)
                let report = try engine.importAuxiliary(from: source, to: destination)
                XCTAssertNil(report.error)
                XCTAssertEqual(report.format, .twoColumn)
                XCTAssertEqual(report.characters, 2000)
                XCTAssertEqual(report.skipped, 5)
                XCTAssertEqual(report.ignored, 3)
                XCTAssertEqual(report.malformed, 1)
                XCTAssertEqual(report.multiCharacter, 1)
                XCTAssertEqual(report.readingMismatch, 0)
                XCTAssertEqual(report.firstIssue?.line, 4)
                XCTAssertEqual(report.firstIssue?.summary, "错 123")
                XCTAssertEqual(report.description, """
                格式：两列形码表
                单字：2000
                跳过：5 行（空行、表头或注释 3，格式错误 1，多字 1，读音不符 0）
                首处跳过的数据：第 4 行，错 123
                """)
                XCTAssertEqual(try engine.auxiliarySource(), .xiaohe)
            }
            let saved = try Data(contentsOf: destination)
            try Data(sample.split(separator: "\n", omittingEmptySubsequences: false).dropLast(2)
                .joined(separator: "\n").utf8).write(to: source)
            let rejected = try engine.importAuxiliary(from: source, to: destination)
            XCTAssertEqual(rejected.characters, 1999)
            XCTAssertEqual(rejected.error, .notXiaohe)
            XCTAssertEqual(try Data(contentsOf: destination), saved)
            XCTAssertEqual(try engine.auxiliarySource(), .xiaohe)
            try engine.loadAuxiliary(at: nil)
            XCTAssertEqual(try engine.auxiliarySource(), .radicalFallback)
        }
    }

    func testImportFailuresAndRimeWithJapaneseDisabled() throws {
        try withScratch { scratch, dictionary in
            var settings = Settings()
            settings.japanese = false
            let engine = try Engine(settings: settings)
            try engine.attachDictionaries(at: dictionary)
            let source = scratch.appendingPathComponent("sample")
            let destination = scratch.appendingPathComponent("aux_xiaohe.tsv")
            XCTAssertEqual(try engine.importAuxiliary(from: source, to: destination).error, .read)
            try Data([0xff, 0xfe, 0x00]).write(to: source)
            let invalid = try engine.importAuxiliary(from: source, to: destination)
            XCTAssertEqual(invalid.error?.description, "无法解码源文件，请使用 UTF-8、带 BOM 的 UTF-16，或 GB18030")
            let rime = "---\nname: m09\n...\n" + Diagnostics.sampleAuxiliaryTable()
                .split(separator: "\n").dropFirst(4).map { "\($0)\t10\n" }.joined()
            try Data(rime.utf8).write(to: source)
            XCTAssertEqual(try engine.importAuxiliary(from: source, to: scratch).error, .write)
            let report = try engine.importAuxiliary(from: source, to: destination)
            XCTAssertNil(report.error)
            XCTAssertEqual(report.format, .rime)
            XCTAssertEqual(report.characters, 2000)
            XCTAssertEqual(report.ignored, 3)
        }
    }

    func testSoundShapeReadingCountsWithAndWithoutJapanese() throws {
        try withScratch { scratch, dictionary in
            let source = scratch.appendingPathComponent("sound-shape")
            let destination = scratch.appendingPathComponent("aux_xiaohe.tsv")
            // 気 has a Mandarin reading in the session fixture's Unihan table only.
            // Since T40b an attached directory supplies that table even with Japanese off.
            try Data("笑\txnqz\n気\tqiab\n".utf8).write(to: source)
            for japanese in [true, false] {
                var settings = Settings()
                settings.japanese = japanese
                let engine = try Engine(settings: settings)
                try engine.attachDictionaries(at: dictionary)
                let report = try engine.importAuxiliary(from: source, to: destination)
                XCTAssertEqual(report.format, .soundShape)
                XCTAssertEqual(report.phoneticRows, 2)
                XCTAssertEqual(report.phoneticMatches, 2, "japanese=\(japanese)")
                XCTAssertEqual(report.readingMismatch, 0, "japanese=\(japanese)")
                XCTAssertEqual(report.error, .notXiaohe)
                XCTAssertTrue(report.description.contains("\n小鹤双拼吻合：2/2"), "japanese=\(japanese)")
            }
        }
    }

    func testStartupAndExternalSettingsReload() throws {
        try withScratch { scratch, dictionary in
            let source = scratch.appendingPathComponent("sample")
            try Data(Diagnostics.sampleAuxiliaryTable().utf8).write(to: source)
            var failures: [InputMethodRuntime.Failure] = []
            let runtime = try makeRuntime(scratch, dictionary, log: { failures.append($0) })
            XCTAssertNil(try runtime.importAuxiliary(from: source).error)
            XCTAssertEqual(try runtime.engine.auxiliarySource(), .off)
            var settings = runtime.settings
            settings.auxiliary = true
            settings.auxiliaryScheme = .xiaohe
            try runtime.file.save(settings)
            runtime.reloadSettings()
            XCTAssertEqual(try runtime.engine.auxiliarySource(), .xiaohe)
            let restarted = try makeRuntime(scratch, dictionary)
            XCTAssertEqual(try restarted.engine.auxiliarySource(), .xiaohe)
            try Data("损坏的表".utf8).write(to: runtime.auxiliaryFile)
            settings.english = false
            try runtime.file.save(settings)
            runtime.reloadSettings()
            XCTAssertEqual(try runtime.engine.auxiliarySource(), .radicalFallback)
            XCTAssertEqual(try makeRuntime(scratch, dictionary, log: { failures.append($0) }).engine.auxiliarySource(),
                           .radicalFallback)
            XCTAssertEqual(failures, [.auxiliaryLoad, .auxiliaryLoad])
            try FileManager.default.removeItem(at: runtime.auxiliaryFile)
            XCTAssertEqual(try makeRuntime(scratch, dictionary, log: { failures.append($0) }).engine.auxiliarySource(),
                           .radicalFallback)
            XCTAssertEqual(failures, [.auxiliaryLoad, .auxiliaryLoad])
        }
    }

    func testAuxiliarySettingsAndImportAlertsInIncognito() throws {
        try withScratch { scratch, dictionary in
            let runtime = try makeRuntime(scratch, dictionary)
            var settings = runtime.settings
            settings.incognito = true
            runtime.save(settings)
            InputMethodRuntime.shared = runtime
            defer { InputMethodRuntime.shared = nil }
            let form = SettingsForm(runtime: runtime)
            func checkMenu(_ selected: Int, fallback: Bool = false) throws {
                form.reload()
                XCTAssertEqual(form.auxiliary.itemTitles, ["关", "部首（内置）", fallback ? "小鹤形（未导入，暂用部首）" : "小鹤形"])
                XCTAssertEqual(form.auxiliary.indexOfSelectedItem, selected)
                XCTAssertEqual(form.showShapeCodes.isEnabled, selected != 0)
                XCTAssertTrue(form.importAuxiliary.isEnabled)
            }
            func select(_ index: Int) throws {
                form.auxiliary.selectItem(at: index)
                form.send(form.auxiliary)
            }
            try checkMenu(0)
            try select(1)
            try checkMenu(1)
            XCTAssertEqual(try runtime.engine.auxiliarySource(), .radical)
            try select(2)
            try checkMenu(2, fallback: true)
            try select(0)
            try checkMenu(0)
            XCTAssertEqual(try runtime.file.load().auxiliaryScheme, .xiaohe)
            let source = scratch.appendingPathComponent("sample")
            try Data(Diagnostics.sampleAuxiliaryTable().utf8).write(to: source)
            let revision = runtime.revision
            let success = AuxiliaryPanels.importTable(from: source, using: runtime)
            XCTAssertTrue(success.succeeded)
            XCTAssertEqual(success.makeAlert().messageText, "小鹤形码表导入成功。")
            XCTAssertTrue(success.detail.hasSuffix("\n\n在『辅助码』里选『小鹤形』即可使用"))
            XCTAssertEqual(runtime.revision, revision + 1)
            XCTAssertFalse(runtime.settings.auxiliary)
            try checkMenu(0)
            try select(2)
            try checkMenu(2)
            let next = AuxiliaryPanels.importTable(from: source, using: runtime)
            XCTAssertTrue(next.succeeded)
            XCTAssertFalse(next.detail.contains("即可使用"))
            try Data("笑\tqz\n".utf8).write(to: source)
            let saved = try Data(contentsOf: runtime.auxiliaryFile)
            let beforeFailure = runtime.revision
            let failure = AuxiliaryPanels.importTable(from: source, using: runtime)
            XCTAssertFalse(failure.succeeded)
            XCTAssertEqual(failure.makeAlert().messageText, "小鹤形码表导入失败。")
            XCTAssertEqual(failure.detail, """
            不像小鹤形码表：至少需要 2,000 个单字，音形表的读音吻合率至少为 90%
            已保留原来的表。
            """)
            XCTAssertEqual(runtime.revision, beforeFailure)
            XCTAssertEqual(try Data(contentsOf: runtime.auxiliaryFile), saved)
            XCTAssertTrue(runtime.settings.incognito)
            XCTAssertEqual(try runtime.engine.auxiliarySource(), .xiaohe)
        }
    }

    func testAuxiliaryKeysWithShuangpinAndQuanpinGuide() throws {
        try withScratch { scratch, dictionary in
            var settings = Settings()
            settings.auxiliary = true
            settings.auxiliaryScheme = .xiaohe
            settings.showShapeCodes = true
            let engine = try Engine(settings: settings)
            try engine.attachDictionaries(at: dictionary)
            let source = scratch.appendingPathComponent("sample")
            try Data((Diagnostics.sampleAuxiliaryTable() + "笑\tab\n笑\tcd\n笑\tzz\n").utf8).write(to: source)
            XCTAssertNil(try engine.importAuxiliary(from: source, to: scratch.appendingPathComponent("aux_xiaohe.tsv")).error)
            let session = try engine.makeSession()
            let context = InputContext(before: "")
            func type(_ keys: String) throws -> Composition {
                let snapshots = try keys.unicodeScalars.map { scalar in
                    let key = Key(character: scalar)
                    if scalar == "[" {
                        return try session.punctuation(key, context: context, repeatMode: .track).composition
                    }
                    return try session.key(key, context: context)
                }
                XCTAssertTrue(snapshots.allSatisfy { $0.handled && $0.commit.isEmpty })
                return try XCTUnwrap(snapshots.last)
            }
            for (scheme, pinyin, guide) in [("xiaohe", "xn", ""), ("quanpin", "xiao", "[")] {
                settings.scheme = scheme
                try engine.update(settings)
                try session.clear()
                XCTAssertNotEqual(try type(pinyin).candidates.first?.text, "笑")
                let prefix = try type(guide + "q")
                XCTAssertEqual(prefix.remaining, pinyin + guide + "q")
                XCTAssertEqual(prefix.candidates.first?.text, "笑")
                XCTAssertEqual(prefix.candidates.first?.note, "ab/cd/qz")
                let full = try type("z")
                XCTAssertEqual(full.remaining, pinyin + guide + "qz")
                XCTAssertEqual(full.candidates.first?.text, "笑")
                XCTAssertEqual(full.candidates.first?.note, "ab/cd/qz")
            }
        }
    }

    private func withScratch(_ run: (URL, URL) throws -> Void) throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }
        try run(directory, URL(fileURLWithPath: path, isDirectory: true))
    }

    private func makeRuntime(_ scratch: URL, _ dictionary: URL,
                             log: @escaping (InputMethodRuntime.Failure) -> Void = { _ in }) throws -> InputMethodRuntime {
        let catalog = scratch.appendingPathComponent("schemes.json")
        try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
        return try InputMethodRuntime(file: SettingsFile(url: scratch.appendingPathComponent("settings.json")),
                                      dictionary: dictionary, schemesURL: catalog, log: log)
    }
}
