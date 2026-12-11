import CoreText
import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class KeyboardTests: XCTestCase {
    private func dictionary() throws -> URL {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"],
                                 "Use the c_fixture session dictionary as described in the iOS README.")
        return URL(fileURLWithPath: path, isDirectory: true)
    }

    private func workspace() throws -> URL {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("fusion-ios-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        addTeardownBlock { try FileManager.default.removeItem(at: directory) }
        return directory
    }

    func testLayoutAtPhoneAndTabletWidthsWithAndWithoutGlobe() throws {
        for width in [320.0, 393, 430, 760, 1024, 1366] {
            for globe in [false, true] {
                let size = KeyboardLayout.fittingSize(width: width, compactHeight: width == 760)
                let layout = KeyboardLayout(size: size, state: KeyState(), english: false, globe: globe,
                                            returnTitle: "搜索", comma: "，")
                XCTAssertEqual(layout.keys.count, globe ? 34 : 33)
                XCTAssertEqual(layout.keys.filter { $0.key == .globe }.count, globe ? 1 : 0)
                for key in layout.keys {
                    XCTAssertTrue(layout.keyArea.contains(key.hit))
                    let center = CGPoint(x: key.cap.midX, y: key.cap.midY)
                    XCTAssertEqual(layout.frame(at: center)?.key, key.key)
                    XCTAssertGreaterThan(key.cap.height, 20)
                    XCTAssertEqual(layout.frame(at: CGPoint(x: key.hit.midX, y: key.hit.minY + 1))?.key, key.key)
                }
                let row = layout.keys.suffix(globe ? 6 : 5)
                XCTAssertEqual(row.last?.label, "搜索")
                for (left, right) in zip(row, row.dropFirst()) {
                    XCTAssertEqual(left.hit.maxX, right.hit.minX, accuracy: 0.001)
                }
                let q = try XCTUnwrap(layout.keys.first { $0.key == .letter("q") })
                XCTAssertTrue(layout.bounds.contains(layout.bubble(for: q)))
                let comma = try XCTUnwrap(row.first { $0.key == .comma })
                let alternatives = layout.punctuationChoices(for: comma, english: false)
                XCTAssertEqual(alternatives.map(\.label), ["。", "？", "！", "、", "；", "："])
                XCTAssertTrue(alternatives.allSatisfy { layout.bounds.contains($0.hit) })
            }
        }
    }

    func testMicrosoftShuangpinAddsSemicolonKeyForIng() throws {
        let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
        for scheme in ["weiruan", "xiaohe", "quanpin"] {
            let layout = KeyboardLayout(size: size, state: KeyState(), english: false, globe: false,
                                        returnTitle: "", comma: "，", scheme: scheme)
            let home = layout.keys.filter { $0.hit.minY == layout.keys.first { $0.key == .letter("a") }?.hit.minY }
            guard scheme == "weiruan" else {
                XCTAssertNil(layout.keys.first { $0.key == .letter(";") }, scheme)
                XCTAssertEqual(home.count, 9, scheme)
                continue
            }
            // Ten home-row keys as wide as the top row, ";" right of L reaching the edge.
            XCTAssertEqual(home.map(\.label), ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";"])
            let q = try XCTUnwrap(layout.keys.first { $0.key == .letter("q") })
            let semicolon = try XCTUnwrap(home.last)
            XCTAssertEqual(semicolon.cap.width, q.cap.width, accuracy: 0.001)
            XCTAssertEqual(semicolon.hit.maxX, layout.keyArea.maxX, accuracy: 0.001)
            XCTAssertEqual(layout.frame(at: CGPoint(x: semicolon.cap.midX, y: semicolon.cap.midY))?.key, .letter(";"))
        }
    }

    func testThirdRowFillsTheWidthOnEveryPanel() throws {
        for width in [402.0, 1032.0] {
            let size = KeyboardLayout.fittingSize(width: width, compactHeight: false)
            var state = KeyState()
            for panel in [KeyboardPanel.letters, .numbers, .symbols] {
                switch panel {
                case .letters: break
                case .numbers: _ = state.tap(.numbers, at: 0)
                case .symbols: _ = state.tap(.more, at: 0)
                }
                XCTAssertEqual(state.panel, panel)
                let layout = KeyboardLayout(size: size, state: state, english: false, globe: false,
                                            returnTitle: "", comma: "，")
                let backspace = try XCTUnwrap(layout.keys.first { $0.key == .backspace })
                let row = layout.keys.filter { $0.hit.minY == backspace.hit.minY }
                let top = layout.keys.filter { $0.hit.minY == layout.keys[0].hit.minY }
                let label = "\(panel) \(width)"
                XCTAssertEqual(row.first?.cap.minX ?? 0, top.first?.cap.minX ?? 1, accuracy: 0.001, label)
                XCTAssertEqual(row.last?.cap.maxX ?? 0, top.last?.cap.maxX ?? 1, accuracy: 0.001, label)
            }
        }
    }

    func testMicrosoftShuangpinSemicolonTypesIngWhileComposing() throws {
        var settings = Settings()
        settings.scheme = "weiruan"
        let harness = Harness(dictionary: try dictionary(), settings: settings)
        harness.type("m;tm")
        XCTAssertEqual(harness.candidates.first?.text, "明天")
        harness.press(.space)
        XCTAssertEqual(harness.host.text, "明天")
        // Outside a composition the same key still types punctuation.
        harness.reset()
        harness.press(.letter(";"))
        XCTAssertEqual(harness.host.text, "；")
    }

    func testPhoneFittingSizeKeepsCandidateBarAndRowsNearSystemHeight() throws {
        for (width, compact, keyHeight) in [(393.0, false, 215.0), (852, true, 160), (1024, false, 215)] {
            let size = KeyboardLayout.fittingSize(width: width, compactHeight: compact)
            let layout = KeyboardLayout(size: size, state: KeyState(), english: false, globe: false,
                                        returnTitle: "换行", comma: "，")
            XCTAssertEqual(size.width, width)
            XCTAssertEqual(size.height, keyHeight + 48)
            XCTAssertEqual(layout.keyArea.minY, 48)
            XCTAssertEqual(layout.keyArea.height, keyHeight)
            let top = try XCTUnwrap(layout.keys.first)
            XCTAssertTrue((36...54).contains(top.hit.height))
            let bottom = try XCTUnwrap(layout.keys.last)
            XCTAssertEqual(size.height - bottom.cap.maxY, compact ? 3 : 5)
            if !compact {
                XCTAssertEqual(top.cap.minY, 53)
                XCTAssertEqual(bottom.cap.maxY - top.cap.minY, 205)
            }
            let bubble = layout.pressBounds(for: top)
            XCTAssertLessThan(bubble.width, 110)
            XCTAssertLessThan(bubble.height, 120)
            XCTAssertTrue(layout.bounds.contains(bubble))
        }
    }

    func testEveryPointInTheKeyAreaHitsAcrossPanelsAndWidths() {
        var numbers = KeyState()
        _ = numbers.tap(.numbers, at: 0)
        var symbols = numbers
        _ = symbols.tap(.more, at: 0)
        for (width, height) in [(402.0, 263.0), (724, 208), (874, 208), (1366, 263), (393.25, 262.75)] {
            for globe in [false, true] {
                for state in [KeyState(), numbers, symbols] {
                    let layout = KeyboardLayout(size: CGSize(width: width, height: height), state: state,
                                                english: false, globe: globe, returnTitle: "", comma: "，")
                    for y in stride(from: layout.keyArea.minY, to: height, by: 1) {
                        for x in stride(from: 0.0, to: width, by: 1) {
                            if layout.frame(at: CGPoint(x: x, y: y)) == nil {
                                return XCTFail("Missing hit at (\(x), \(y)), size \(width)×\(height), \(state.panel), globe=\(globe)")
                            }
                        }
                    }
                    // Test the fractional boundaries of each row and key too, including the bottom-right pixel.
                    for key in layout.keys {
                        XCTAssertEqual(layout.frame(at: CGPoint(x: key.hit.minX, y: key.hit.minY))?.key, key.key)
                    }
                    XCTAssertEqual(layout.frame(at: CGPoint(x: width.nextDown, y: height.nextDown))?.key, .enter)
                    XCTAssertNil(layout.frame(at: CGPoint(x: 0, y: layout.keyArea.minY.nextDown)))
                }
            }
        }
    }

    func testEdgeHitsExtendToTheRailsWithoutChangingTheCaps() throws {
        for (width, height) in [(402.0, 263.0), (724, 208), (1366, 263)] {
            for globe in [false, true] {
                let layout = KeyboardLayout(size: CGSize(width: width, height: height), state: KeyState(),
                                            english: false, globe: globe, returnTitle: "", comma: "，")
                let usableWidth = min(width, 840)
                let unit = (usableWidth - 8) / 10
                let leftKeys: [KeyboardKey] = [.letter("q"), .letter("a"), .shift, .numbers]
                let rightKeys: [KeyboardKey] = [.letter("p"), .letter("l"), .backspace, .enter]
                for (row, keys) in zip(leftKeys, rightKeys).enumerated() {
                    let y = layout.keyArea.minY + (CGFloat(row) + 0.5) * layout.keyArea.height / 4
                    let left = try XCTUnwrap(layout.frame(at: CGPoint(x: 0.5, y: y)))
                    let right = try XCTUnwrap(layout.frame(at: CGPoint(x: width - 0.5, y: y)))
                    XCTAssertEqual(left.key, keys.0)
                    XCTAssertEqual(right.key, keys.1)
                    let capInset = (width - usableWidth) / 2 + 4 + (row == 1 ? unit / 2 : 0) + 3.25
                    XCTAssertEqual(left.cap.minX, capInset, accuracy: 0.001)
                    XCTAssertEqual(right.cap.maxX, width - capInset, accuracy: 0.001)
                }
            }
        }
    }

    func testTemporaryPortraitAndLandscapeHeightsDoNotProduceAViewport() {
        for (width, height, target) in [(874.0, 402.0, 208.0), (874, 263, 208), (724, 227, 208),
                                        (402, 444, 263), (402, 488, 263),
                                        (402, 262.49, 263), (402, 263.51, 263)] {
            XCTAssertNil(KeyboardViewport(size: CGSize(width: width, height: height), hostWidth: width,
                                          targetHeight: target, scale: 3))
        }
        for (width, height, target) in [(724.0, 208.0, 208.0), (402, 263, 263), (402, 262.5, 263), (402, 263.5, 263)] {
            XCTAssertNotNil(KeyboardViewport(size: CGSize(width: width, height: height), hostWidth: width,
                                             targetHeight: target, scale: 3))
        }
    }

    func testViewportWaitsForTheHostWidthToSettle() throws {
        XCTAssertNil(KeyboardViewport(size: CGSize(width: 874, height: 208), hostWidth: 724,
                                      targetHeight: 208, scale: 3))
        let provisional = try XCTUnwrap(KeyboardViewport(size: CGSize(width: 874, height: 208), hostWidth: 874,
                                                         targetHeight: 208, scale: 3))
        let final = try XCTUnwrap(KeyboardViewport(size: CGSize(width: 724, height: 208), hostWidth: 724,
                                                   targetHeight: 208, scale: 3))
        var gate = KeyboardViewportGate()
        XCTAssertFalse(gate.confirmFrame(provisional))
        gate.layoutChanged(to: final)
        XCTAssertFalse(gate.confirmFrame(final))
        gate.layoutChanged(to: final)
        XCTAssertTrue(gate.confirmFrame(final))
        gate.layoutChanged(to: nil)
        XCTAssertFalse(gate.confirmFrame(final))
        XCTAssertTrue(gate.confirmFrame(final))
    }

    func testAppearanceChangesInvalidateTheKeyArea() {
        var appearance = KeyboardAppearance()
        func style(_ appearance: KeyboardAppearance) -> KeyAreaStyle {
            KeyAreaStyle(size: CGSize(width: 402, height: 260), scale: 3, dark: appearance.dark,
                         state: KeyState(), english: false, globe: false, returnTitle: "换行")
        }
        appearance.update(systemDark: false, hostDark: false)
        let light = style(appearance)
        // A trait change must work with a proxy still reporting the old style.
        appearance.update(systemDark: true, hostDark: false)
        let dark = style(appearance)
        XCTAssertTrue(dark.dark)
        XCTAssertNotEqual(dark, light)
        appearance.update(systemDark: true, hostDark: false)
        XCTAssertEqual(style(appearance), dark)

        // The host can also change its own preference with an unchanged system trait.
        appearance.update(systemDark: false, hostDark: nil)
        XCTAssertEqual(style(appearance), light)
        appearance.update(systemDark: false, hostDark: true)
        XCTAssertEqual(style(appearance), dark)
        appearance.update(systemDark: false, hostDark: false)
        XCTAssertEqual(style(appearance), light)
    }

    func testPanelsCaseAndSessionKeyMapping() throws {
        var keys = KeyState()
        func tap(_ key: KeyboardKey, _ time: Double) -> InputAction? { keys.tap(key, at: time) }
        XCTAssertEqual(tap(.letter("a"), 0.1), .key(Key(character: "a"), 0.1))
        XCTAssertNil(tap(.shift, 0.2))
        XCTAssertEqual(tap(.letter("b"), 0.3), .key(Key(character: "B", modifiers: .shift), 0.3))
        XCTAssertEqual(keys.shift, .lower)
        XCTAssertNil(tap(.shift, 0.4))
        XCTAssertNil(tap(.shift, 0.5))
        XCTAssertEqual(tap(.letter("c"), 0.6), .key(Key(character: "C", modifiers: .shift), 0.6))
        XCTAssertEqual(keys.shift, .locked)
        XCTAssertNil(tap(.shift, 0.7))
        XCTAssertEqual(keys.shift, .lower)
        XCTAssertNil(tap(.numbers, 0.8))
        XCTAssertEqual(keys.panel, .numbers)
        XCTAssertEqual(tap(.digit("4"), 0.9), .digit("4"))
        XCTAssertNil(tap(.more, 1.0))
        XCTAssertEqual(keys.panel, .symbols)
        XCTAssertEqual(tap(.symbol("$"), 1.1), .key(Key(character: "$"), 1.1))
        XCTAssertNil(tap(.alphabet, 1.2))
        XCTAssertEqual(keys.panel, .letters)
        XCTAssertEqual(tap(.space, 1.3), .key(Key(character: " "), 1.3))
        XCTAssertEqual(tap(.enter, 1.4), .key(Key(.enter), 1.4))
        XCTAssertEqual(keys.tap(.backspace, at: 1.5, repeating: true), .key(Key(.backspace, modifiers: .repeating), 1.5))
        XCTAssertEqual(tap(.english, 1.6), .toggleEnglish)
    }

    func testSchemeBadgeNumericReturnAndFilterRail() throws {
        let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
        var keys = KeyState()
        _ = keys.tap(.numbers, at: 0)
        for (scheme, badge) in [("quanpin", "拼"), ("xiaohe", "鹤"), ("weiruan", "微")] {
            let layout = KeyboardLayout(size: size, state: keys, english: false, globe: false,
                                        returnTitle: "", comma: "，", scheme: scheme)
            XCTAssertEqual(layout.keys.first { $0.key == .space }?.label, badge)
            XCTAssertEqual(layout.keys.first { $0.key == .alphabet }?.label, "拼音")
            XCTAssertEqual(layout.keys.first { $0.key == .enter }?.label, "")
        }
        let english = KeyboardLayout(size: size, state: keys, english: true, globe: true,
                                     returnTitle: "发送", comma: ",")
        XCTAssertEqual(english.keys.first { $0.key == .space }?.label, "")
        XCTAssertEqual(english.keys.first { $0.key == .english }?.label, "英")
        XCTAssertEqual(english.keys.first { $0.key == .enter }?.label, "发送")
        let bar = BarLayout(width: size.width, hasCandidates: true, overlay: .candidates)
        XCTAssertEqual(bar.expand?.title, "收起候选")
        let panel = CandidatePanelLayout(area: english.keyArea, selected: .chinese, active: true,
                                         japanese: false, english: true)
        XCTAssertEqual(panel.filters.map(\.title), ["全", "中", "日", "英"])
        XCTAssertEqual(panel.filters.map(\.enabled), [true, true, false, true])
        XCTAssertTrue(panel.filters.allSatisfy { $0.rect.minX > panel.list.maxX && $0.rect.minY >= bar.content.maxY })
    }

    func testDeleteRepeatAcceleratesAndDoesNotBecomeUnbounded() {
        XCTAssertEqual(DeleteRepeat.delay, 0.42)
        XCTAssertGreaterThan(DeleteRepeat.delay, DeleteRepeat.interval(after: 1))
        XCTAssertGreaterThan(DeleteRepeat.interval(after: 1), DeleteRepeat.interval(after: 8))
        XCTAssertGreaterThan(DeleteRepeat.interval(after: 8), DeleteRepeat.interval(after: 15))
        XCTAssertEqual(DeleteRepeat.interval(after: 200), DeleteRepeat.interval(after: 15))
    }

    func testLongCandidatesAndNotesHaveRoomInStripAndGrid() throws {
        let items = [
            CandidateItem(text: "日本語", note: "にほんご", japanese: true),
            CandidateItem(text: String(repeating: "长候选", count: 30), note: "ausführlicher Kommentar"),
            CandidateItem(text: "コンピューター", note: "computer", japanese: true),
        ]
        let theme = KeyboardTheme(dark: false)
        let strip = CandidateLayout(items: items, width: 250, theme: theme, highlightFirst: true)
        XCTAssertGreaterThan(strip.size.width, 250)
        XCTAssertEqual(strip.cells[1].text.lines.count, 1)
        XCTAssertTrue(strip.cells.allSatisfy { $0.noteOrigin == nil })
        let grid = CandidateLayout(items: items, width: 320, theme: theme, grid: true)
        XCTAssertGreaterThan(grid.cells[1].text.lines.count, 1)
        for cell in grid.cells {
            let note = try XCTUnwrap(cell.noteOrigin)
            XCTAssertEqual(note.x, cell.textOrigin.x)
            XCTAssertGreaterThanOrEqual(note.y, cell.textOrigin.y + cell.text.height)
            XCTAssertLessThanOrEqual(note.y + cell.note.height, cell.frame.maxY)
            XCTAssertLessThanOrEqual(cell.frame.maxX, 320)
        }
    }

    func testOnlyAnnotatedRowsReserveNoteHeightAndAlignText() throws {
        let items = [
            CandidateItem(text: "你"), CandidateItem(text: "似", note: "に", japanese: true),
            CandidateItem(text: "年"), CandidateItem(text: "泥"),
        ]
        let theme = KeyboardTheme(dark: false)
        let grid = CandidateLayout(items: items, width: 110, theme: theme, grid: true)
        let first = grid.cells[0], annotated = grid.cells[1], nextRow = grid.cells[2]
        XCTAssertEqual(first.frame.minY, annotated.frame.minY)
        XCTAssertEqual(nextRow.frame.minY, first.frame.maxY)
        XCTAssertGreaterThan(annotated.frame.height, nextRow.frame.height)
        XCTAssertEqual(first.frame.height, annotated.frame.height)
        XCTAssertEqual(first.textOrigin.y, annotated.textOrigin.y)
        XCTAssertNil(first.noteOrigin)
        XCTAssertEqual(try XCTUnwrap(annotated.noteOrigin).x, annotated.textOrigin.x)

        let strip = CandidateLayout(items: items, width: 110, theme: theme)
        let expandedHeader = CandidateLayout(items: items, width: 110, theme: theme, headerNotes: true)
        let skip = strip.fittingItems(in: 110)
        let lower = CandidateLayout(items: items, width: 110, theme: theme, grid: true, skip: skip)
        XCTAssertEqual(skip, 2)
        XCTAssertEqual(lower.cells.map(\.index), [2, 3])
        XCTAssertTrue(strip.cells.allSatisfy { $0.noteOrigin == nil })
        XCTAssertNotNil(expandedHeader.cells[1].noteOrigin)
    }

    func testCandidatesWithoutGlyphsAreHiddenAndKeepTheirIndex() throws {
        // Plane 4 is reserved and has no font, so it stands in for the many CJK Extension B and
        // later ideographs that only the LastResort font draws, as a box.
        let box = String(try XCTUnwrap(Unicode.Scalar(0x40000)))
        let items = [
            CandidateItem(text: box),
            CandidateItem(text: "寿司", note: "すし", japanese: true),
            CandidateItem(text: box + "子"),
            // Extension B–F characters that system fonts draw stay: a standard Chinese character
            // (𬌗, Extension E) and a JIS X 0213 kanji (𠮟, Extension B).
            CandidateItem(text: "牙𬌗"),
            CandidateItem(text: "𠮟る", note: "しかる", japanese: true),
            CandidateItem(text: box, japanese: true),
            CandidateItem(text: "すし", japanese: true),
            CandidateItem(text: "sushi"),
        ]
        XCTAssertFalse(TextLayout.canDraw(box, japanese: false))
        XCTAssertFalse(TextLayout.canDraw(box, japanese: false), "cached result")
        XCTAssertTrue(TextLayout.canDraw("素食", japanese: false))
        XCTAssertTrue(TextLayout.canDraw("😀", japanese: false))

        let theme = KeyboardTheme(dark: false)
        // Space commits the first candidate, so it shows even as a box.
        let strip = CandidateLayout(items: items, width: 1000, theme: theme, highlightFirst: true)
        XCTAssertEqual(strip.cells.map(\.index), [0, 1, 3, 4, 6, 7])
        XCTAssertEqual(strip.fittingItems(in: 2000), items.count)
        let grid = CandidateLayout(items: items, width: 320, theme: theme, grid: true, skip: 1)
        XCTAssertEqual(grid.cells.map(\.index), [1, 3, 4, 6, 7])
        XCTAssertEqual(grid.rows.flatMap { Array($0) }, Array(grid.cells.indices))

        // The grid continues after the last strip cell, past hidden items without a cell.
        let twoCells = strip.cells[1].frame.maxX
        XCTAssertEqual(strip.fittingCount(in: twoCells), 2)
        XCTAssertEqual(strip.fittingItems(in: twoCells), 2)
        let lower = CandidateLayout(items: items, width: 320, theme: theme, grid: true,
                                    skip: strip.fittingItems(in: twoCells))
        XCTAssertEqual(lower.cells.map(\.index), [3, 4, 6, 7])
        let threeCells = strip.cells[2].frame.maxX
        XCTAssertEqual(strip.fittingCount(in: threeCells), 3)
        XCTAssertEqual(strip.fittingItems(in: threeCells), 4)
    }

    func testExpandedCandidatesOfFullDictionaryDrawNoBoxes() throws {
        guard let path = ProcessInfo.processInfo.environment["FUSION_IME_FULL_DICT"], !path.isEmpty else {
            throw XCTSkip("Set FUSION_IME_FULL_DICT to check the expanded candidates of the full dictionary.")
        }
        func drawsBox(_ lines: [CTLine]) -> Bool {
            lines.contains { line in
                (CTLineGetGlyphRuns(line) as? [CTRun] ?? []).contains { run in
                    let attributes = CTRunGetAttributes(run) as NSDictionary
                    let font = attributes[kCTFontAttributeName as String] as! CTFont
                    return CTFontCopyPostScriptName(font) as String == "LastResort"
                }
            }
        }
        var settings = AppPreferences.defaults
        settings.incognito = true
        let harness = Harness(dictionary: URL(fileURLWithPath: path, isDirectory: true), settings: settings)
        XCTAssertFalse(harness.typing.dictionaryFailed, path)
        let theme = KeyboardTheme(dark: false)
        // In the full dictionary, sushi lists Extension A characters from page 13 and Extension B
        // to H characters on pages 17-25. a and zhua have Extension B characters on page 1.
        for keys in ["sushi", "a", "zhua"] {
            harness.reset()
            harness.type(keys)
            var items = harness.candidates.map(CandidateItem.init)
            while let page = harness.typing.composition?.page, page.hasNext, page.index < 30 {
                XCTAssertTrue(harness.typing.goToPage(page.index + 1, host: harness.host))
                items += harness.candidates.map(CandidateItem.init)
            }
            let grid = CandidateLayout(items: items, width: 1000, theme: theme, grid: true)
            for cell in grid.cells {
                XCTAssertFalse(drawsBox(cell.text.lines), "\(keys): \(items[cell.index].text)")
            }
            let hidden = Set(items.indices).subtracting(grid.cells.map(\.index))
            for index in hidden {
                let text = TextLayout(items[index].text, size: CandidateLayout.pointSize, color: theme.text,
                                      japanese: items[index].japanese)
                XCTAssertTrue(drawsBox(text.lines), "\(keys): \(items[index].text)")
            }
            if keys == "sushi" {
                // PingFang draws Extension A, so those rare characters stay.
                XCTAssertTrue(grid.cells.contains {
                    items[$0.index].text.unicodeScalars.allSatisfy { (0x3400...0x4DBF).contains($0.value) }
                })
            }
            print("\(keys): \(items.count) candidates, \(hidden.count) hidden")
        }
    }

    func testDelayedHostEditMatchesOnlyItsOwnDocumentAndCursor() {
        let document = UUID()
        let old = DocumentPosition(document: document, before: "这是", after: "示例", selection: "旧")
        let expected = old.inserting("中国")
        let observed = DocumentPosition(document: document, before: "中国", after: "示", selection: nil)
        let moved = DocumentPosition(document: document, before: "这是", after: "中国示例", selection: nil)
        let other = DocumentPosition(document: UUID(), before: "中国", after: "示", selection: nil)
        XCTAssertTrue(expected.matchesOwnEdit(observed))
        XCTAssertFalse(expected.matchesOwnEdit(old))
        XCTAssertFalse(expected.matchesOwnEdit(moved))
        XCTAssertFalse(expected.matchesOwnEdit(other))
        XCTAssertEqual(expected.deletingBackward().before, "这是中")
        XCTAssertEqual(old.deletingBackward().before, "这是")
        let bounded = DocumentPosition(document: document, before: String(repeating: "前", count: 300),
                                       after: nil, selection: nil)
        XCTAssertEqual(bounded.before?.count, 256)
    }

    func testDocumentPositionsWithNoIdentifierUseObservableText() {
        let original = DocumentPosition(document: nil, before: "example", after: "尾", selection: nil)
        XCTAssertEqual(original, DocumentPosition(document: nil, before: "example", after: "尾", selection: ""))
        let expected = original.inserting("中国")
        let observed = DocumentPosition(document: nil, before: "中国", after: "尾", selection: nil)
        let unavailable = DocumentPosition(document: nil, before: nil, after: "尾", selection: nil)
        let moved = DocumentPosition(document: nil, before: nil, after: "另一处", selection: nil)
        let identified = DocumentPosition(document: UUID(), before: "中国", after: "尾", selection: nil)
        XCTAssertNotEqual(expected, original)
        XCTAssertTrue(expected.matchesOwnEdit(observed))
        XCTAssertFalse(expected.matchesOwnEdit(unavailable))
        XCTAssertFalse(expected.matchesOwnEdit(identified))
        XCTAssertTrue(expected.isAwaitingOwnEdit(from: original, observed: original))
        XCTAssertTrue(expected.isAwaitingOwnEdit(from: original, observed: unavailable))
        XCTAssertFalse(expected.isAwaitingOwnEdit(from: original, observed: moved))
        XCTAssertFalse(expected.isAwaitingOwnEdit(from: original, observed: identified))
    }

    func testStartupReplaysEditsAndReadsLiveHostContext() throws {
        let startup = StartupInput()
        let host = DiagnosticHost()
        for letter in "zhongguox".unicodeScalars { startup.send(.key(Key(character: letter), 0), to: host) }
        startup.send(.key(Key(.backspace), 0), to: host)
        startup.send(.digit("7"), to: host)
        startup.send(.key(Key(character: "a"), 0), to: host)
        startup.send(.key(Key(.enter), 0), to: host)
        XCTAssertTrue(host.text.isEmpty)
        startup.ready(Typing(dictionary: try dictionary()), host: host)
        XCTAssertEqual(host.text, "中国7a")
    }

    func testStartupFinishesWithoutSendingOldKeystrokesToNewDocument() throws {
        let startup = StartupInput()
        let old = DiagnosticHost()
        startup.send(.key(Key(character: "a"), 0), to: old)
        startup.finish(host: old)
        XCTAssertEqual(old.text, "a")
        let next = DiagnosticHost()
        startup.ready(Typing(dictionary: try dictionary()), host: next)
        XCTAssertTrue(next.text.isEmpty)
    }

    @MainActor
    func testOverlappingPresentationsShareOneLoadAndKeepTheirDocumentsSeparate() async throws {
        let dictionary = try dictionary()
        let directory = try workspace()
        let loadLock = NSLock()
        var loads = 0
        let shared = SharedTyping {
            loadLock.withLock { loads += 1 }
            return Typing(dictionary: dictionary, directory: directory)
        }
        let oldInput = StartupInput()
        let oldHost = DiagnosticHost()
        shared.begin(oldInput) { [weak oldInput, weak shared] in
            guard let oldInput else { return }
            oldInput.finish(host: oldHost)
            shared?.end(oldInput)
        }
        let ready = expectation(description: "both presentations observed the engine")
        ready.expectedFulfillmentCount = 2
        shared.load { _ in ready.fulfill() }
        shared.load { _ in ready.fulfill() }
        oldInput.send(.key(Key(character: "a"), 0), to: oldHost)
        await fulfillment(of: [ready], timeout: 5)
        shared.attach(oldInput, host: oldHost)
        let typing = try XCTUnwrap(oldInput.typing)
        XCTAssertFalse(typing.dictionaryFailed)
        XCTAssertEqual(typing.composition?.remaining, "a")
        var settings = typing.settings
        settings.scheme = "xiaohe"
        XCTAssertTrue(typing.replaceSettings(settings))
        XCTAssertTrue(typing.memoryAttached)

        let nextInput = StartupInput()
        let nextHost = DiagnosticHost()
        shared.begin(nextInput) {}
        shared.end(oldInput) // A late disappearance cannot clear or take over the new session.
        shared.attach(oldInput, host: oldHost)
        shared.attach(nextInput, host: nextHost)
        XCTAssertNil(oldInput.typing)
        XCTAssertTrue(nextInput.typing === typing)
        XCTAssertEqual(nextInput.typing?.settings.scheme, "xiaohe")
        XCTAssertTrue(nextInput.typing?.memoryAttached == true)
        XCTAssertNil(typing.composition)
        XCTAssertEqual(oldHost.text, "a")
        XCTAssertTrue(nextHost.text.isEmpty)
        shared.load { XCTAssertEqual($0, shared.readyAt) }
        XCTAssertEqual(loadLock.withLock { loads }, 1)
    }

    @MainActor
    func testSharedEngineDoesNotRetainAbandonedPresentationOrItsPrediction() async throws {
        let dictionary = try dictionary()
        let shared = SharedTyping { Typing(dictionary: dictionary) }
        let ready = expectation(description: "engine loaded")
        shared.load { _ in ready.fulfill() }
        await fulfillment(of: [ready], timeout: 5)

        let oldHost = DiagnosticHost()
        var oldInput: StartupInput? = StartupInput()
        let abandoned = { [weak oldInput] in oldInput }
        do {
            let input = try XCTUnwrap(oldInput)
            shared.begin(input) {}
            shared.attach(input, host: oldHost)
            for letter in "zhongguo ".unicodeScalars { input.send(.key(Key(character: letter), 0), to: oldHost) }
            XCTAssertEqual(oldHost.text, "中国")
            XCTAssertTrue(input.typing?.composition?.isPredicting == true)
        }
        oldInput = nil
        XCTAssertNil(abandoned())

        let nextHost = DiagnosticHost()
        let nextInput = StartupInput()
        shared.begin(nextInput) {}
        shared.attach(nextInput, host: nextHost)
        XCTAssertNotNil(nextInput.typing)
        XCTAssertNil(nextInput.typing?.composition)
        nextInput.send(.select(0), to: nextHost)
        XCTAssertTrue(nextHost.text.isEmpty)
    }

    func testUppercaseAndEnglishModeUseSharedSession() throws {
        let harness = Harness(dictionary: try dictionary(), settings: Settings())
        harness.type("i")
        harness.press(.shift)
        harness.type("phone")
        XCTAssertEqual(harness.typing.composition?.remaining, "iPhone")
        harness.press(.english)
        XCTAssertEqual(harness.host.text, "iPhone")
        XCTAssertTrue(harness.typing.settings.englishMode)
        harness.type("abc")
        harness.press(.enter)
        harness.press(.backspace)
        XCTAssertEqual(harness.host.text, "iPhoneabc")
        XCTAssertFalse(harness.typing.composition?.isActive ?? false)
    }

    func testMobileOnlyLiteralAndPredictionBehavior() throws {
        var settings = Settings()
        settings.predictAfterCommit = true
        let harness = Harness(dictionary: try dictionary(), settings: settings)
        harness.type("zhongguo")
        harness.press(.numbers)
        harness.press(.digit("1"))
        XCTAssertEqual(harness.host.text, "中国1")
        XCTAssertFalse(harness.typing.composition?.isPredicting ?? false)
        harness.reset()
        harness.type("zhongguo")
        harness.press(.space)
        XCTAssertTrue(harness.typing.composition?.isPredicting == true)
        if let candidate = harness.candidates.first {
            harness.send(.select(0))
            XCTAssertEqual(harness.host.text, "中国" + candidate.text)
        }
        harness.reset()
        harness.type("zhongguo")
        harness.press(.symbol("？"))
        XCTAssertEqual(harness.host.text, "中国？")
    }

    func testRapidCommitKeysMatchSerialTypingWhenPredictionHasNotRun() throws {
        var settings = Settings()
        settings.predictAfterCommit = true
        let dictionary = try dictionary()

        func replay(deferred: Bool) throws -> String {
            let harness = Harness(dictionary: dictionary, settings: settings)
            harness.type("zhongguo")
            harness.send(.key(Key(character: " "), 1), deferPrediction: deferred)
            XCTAssertEqual(harness.host.text, "中国")
            XCTAssertEqual(harness.typing.hasPendingPrediction, deferred)
            XCTAssertEqual(harness.typing.composition?.isPredicting, !deferred)

            harness.type("z")
            XCTAssertNil(harness.typing.publishPendingPrediction())
            XCTAssertEqual(harness.typing.composition?.remaining, "z")
            harness.type("hongguo")
            let index = try XCTUnwrap(harness.candidates.firstIndex { $0.text == "中国" })
            harness.send(.select(index), deferPrediction: deferred)
            XCTAssertEqual(harness.host.text, "中国中国")
            XCTAssertEqual(harness.typing.hasPendingPrediction, deferred)

            harness.type("zhongguo")
            harness.send(.digit("7"), deferPrediction: deferred)
            XCTAssertNil(harness.typing.publishPendingPrediction())
            XCTAssertEqual(harness.host.text, "中国中国中国7")
            harness.type("zhongguo")
            harness.send(.key(Key(character: ","), 2), deferPrediction: deferred)
            harness.type("nihao")
            harness.send(.key(Key(.enter), 3), deferPrediction: deferred)
            return harness.host.text
        }

        let rapid = try replay(deferred: true)
        XCTAssertEqual(rapid, try replay(deferred: false))
        XCTAssertEqual(rapid, "中国中国中国7中国，nihao")
    }

    func testDeferredPredictionIsOneShotAndDoesNotSurviveFinishing() throws {
        var settings = Settings()
        settings.predictAfterCommit = true
        let harness = Harness(dictionary: try dictionary(), settings: settings)

        harness.type("zhongguo")
        harness.send(.select(0), deferPrediction: true)
        XCTAssertEqual(harness.host.text, "中国")
        XCTAssertTrue(harness.candidates.isEmpty)
        XCTAssertNotNil(harness.typing.publishPendingPrediction())
        XCTAssertTrue(harness.typing.composition?.isPredicting == true)
        XCTAssertNil(harness.typing.publishPendingPrediction())
        XCTAssertEqual(harness.host.text, "中国")
        let follower = try XCTUnwrap(harness.candidates.first)
        harness.send(.select(0), deferPrediction: true)
        XCTAssertEqual(harness.host.text, "中国" + follower.text)
        XCTAssertTrue(harness.typing.hasPendingPrediction)

        harness.send(.finish)
        XCTAssertNil(harness.typing.publishPendingPrediction())
        XCTAssertTrue(harness.candidates.isEmpty)
        XCTAssertEqual(harness.host.text, "中国" + follower.text)
    }

    func testFinishUnmarksPartiallySelectedReading() throws {
        var settings = Settings()
        settings.scheme = "xiaohe"
        let harness = Harness(dictionary: try dictionary(), settings: settings)
        harness.type("xnhe")
        let first = try XCTUnwrap(harness.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
        harness.send(.select(first))
        XCTAssertEqual(harness.typing.composition?.selected, "小")
        let marked = try XCTUnwrap(harness.host.marked)
        XCTAssertTrue(marked.hasPrefix("小 "))
        harness.send(.finish)
        XCTAssertEqual(harness.host.text, marked)
        XCTAssertNil(harness.typing.composition)
    }

    func testPagingLanguageAndKanaNotes() throws {
        let harness = Harness(dictionary: try dictionary(), settings: Settings())
        harness.type("nihongo")
        let japanese = try XCTUnwrap(harness.candidates.first { $0.text == "日本語" })
        XCTAssertTrue(japanese.needsKanaNote)
        XCTAssertTrue(japanese.note.contains("にほんご"))
        harness.send(.language)
        if harness.typing.composition?.forcedLanguage != .japanese { harness.send(.language) }
        XCTAssertEqual(harness.typing.composition?.forcedLanguage, .japanese)
        harness.reset()
        harness.type("shi")
        XCTAssertTrue(harness.typing.composition?.page.hasNext == true)
        harness.send(.nextPage)
        XCTAssertEqual(harness.typing.composition?.page.index, 1)
        harness.send(.previousPage)
        XCTAssertEqual(harness.typing.composition?.page.index, 0)
    }

    func testSharedPunctuationAndRepeatAtTheSameCursor() throws {
        let host = DiagnosticHost()
        // The English case below is the follow-language behaviour; always
        // fullwidth is the default since 2026-12-10.
        var followLanguage = Settings()
        followLanguage.punctuation = .followLanguage
        let typing = Typing(dictionary: try dictionary(), settings: followLanguage)
        // T63: repeated commas cycle ， → 、 → , → ， at the same cursor.
        for (time, comma) in [(1.0, "，"), (1.1, "、"), (1.2, ","), (1.3, "，")] {
            typing.send(.key(Key(character: ","), time), to: host)
            XCTAssertEqual(host.text, comma)
        }
        typing.send(.finish, to: host)
        typing.send(.key(Key(character: ","), 1.4), to: host)
        XCTAssertEqual(host.text, "，，")

        // English context starts the same cycle from the halfwidth comma.
        let english = DiagnosticHost()
        english.text = "article"
        let englishTyping = Typing(dictionary: try dictionary(), settings: followLanguage)
        for (time, comma) in [(2.0, ","), (2.1, "，"), (2.2, "、")] {
            englishTyping.send(.key(Key(character: ","), time), to: english)
            XCTAssertEqual(english.text, "article" + comma)
        }
    }

    func testBottomCommaUsesSharedPunctuationInChineseAndEnglish() throws {
        var settings = Settings()
        settings.predictAfterCommit = true
        let harness = Harness(dictionary: try dictionary(), settings: settings)
        harness.host.text = "example "
        harness.type("zhongguo")
        harness.press(.space)
        XCTAssertEqual(harness.host.text, "example 中国")
        XCTAssertTrue(harness.typing.composition?.isPredicting == true)
        XCTAssertEqual(harness.typing.commaTitle(before: harness.host.beforeInput), "，")
        XCTAssertEqual(harness.typing.commaTitle(before: nil), "，")
        harness.press(.comma)
        XCTAssertEqual(harness.host.text, "example 中国，")
        harness.press(.english)
        XCTAssertEqual(harness.typing.commaTitle(before: harness.host.beforeInput), ",")
        harness.press(.comma)
        XCTAssertEqual(harness.host.text, "example 中国，,")
    }

    func testCommaPreviewRespectsContextAndFullwidthSetting() throws {
        let dictionary = try dictionary()
        var followLanguage = Settings()
        followLanguage.punctuation = .followLanguage
        let typing = Typing(dictionary: dictionary, settings: followLanguage)
        let host = DiagnosticHost()
        // T63: the first comma after Japanese is also ，; 、 comes from repeating.
        for (prefix, comma) in [("日本語です", "，"), ("article", ","), ("中国1", ","), ("中国", "，")] {
            host.text = prefix
            XCTAssertEqual(typing.commaTitle(before: host.beforeInput), comma)
            typing.send(.key(Key(character: ","), 0), to: host)
            XCTAssertEqual(host.text, prefix + comma)
            typing.send(.finish, to: host)
        }
        // T64: always fullwidth shows ， after English too, but keeps , after digits.
        var fullwidth = Settings()
        fullwidth.punctuation = .alwaysFullwidth
        let fullwidthTyping = Typing(dictionary: dictionary, settings: fullwidth)
        XCTAssertEqual(fullwidthTyping.commaTitle(before: "article"), "，")
        XCTAssertEqual(fullwidthTyping.commaTitle(before: "中国1"), ",")
    }

    func testFullwidthPunctuationStillRepeats() throws {
        // T64: repeating is on in both punctuation modes; only pure English mode turns it off.
        var fullwidth = Settings()
        fullwidth.punctuation = .alwaysFullwidth
        let typing = Typing(dictionary: try dictionary(), settings: fullwidth)
        let host = DiagnosticHost()
        host.text = "article"
        for (time, comma) in [(1.0, "，"), (1.1, "、"), (1.2, ","), (1.3, "，")] {
            typing.send(.key(Key(character: ","), time), to: host)
            XCTAssertEqual(host.text, "article" + comma)
        }

        var english = Settings()
        english.punctuation = .alwaysFullwidth
        english.englishMode = true
        let englishTyping = Typing(dictionary: try dictionary(), settings: english)
        let englishHost = DiagnosticHost()
        englishTyping.send(.key(Key(character: ","), 2.0), to: englishHost)
        englishTyping.send(.key(Key(character: ","), 2.1), to: englishHost)
        XCTAssertEqual(englishHost.text, ",,")
    }

    func testStorageAndDictionaryFailuresRemainUsable() throws {
        let directory = try workspace()
        let notADirectory = directory.appendingPathComponent("file")
        try Data([0]).write(to: notADirectory)
        let host = DiagnosticHost()
        var issues: [InputIssue] = []
        let typing = Typing(dictionary: try dictionary(), directory: notADirectory, diagnostic: { issues.append($0) })
        XCTAssertTrue(typing.memoryUnsaved)
        XCTAssertEqual(typing.containerWritable, false)
        XCTAssertTrue(issues.contains(.memory))
        var settings = typing.settings
        settings.japanese = false
        XCTAssertTrue(typing.replaceSettings(settings))
        XCTAssertFalse(typing.settings.japanese)
        for letter in "zhongguo".unicodeScalars { typing.send(.key(Key(character: letter), 0), to: host) }
        typing.send(.key(Key(character: " "), 0), to: host)
        XCTAssertEqual(host.text, "中国")

        host.text = ""
        let fallback = Typing(dictionary: directory, diagnostic: { issues.append($0) })
        XCTAssertTrue(fallback.dictionaryFailed)
        fallback.send(.key(Key(character: "a"), 0), to: host)
        fallback.send(.digit("1"), to: host)
        fallback.send(.key(Key(.backspace), 0), to: host)
        XCTAssertEqual(host.text, "a")
        XCTAssertTrue(issues.contains(.dictionary))
    }
}
