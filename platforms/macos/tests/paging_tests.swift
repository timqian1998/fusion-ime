import AppKit
import Carbon
import FusionKit
import InputMethodKit
import XCTest
@testable import FusionInputMethod

/// M34, the Mac side of T76: which keys page is a setting. The rules are in the
/// shared session; these tests press the keys through the real controller, on
/// display subpages (M12) as well as on the session's own pages.
final class PagingTests: XCTestCase {
    private struct Position: Equatable {
        let page: Int
        let subpage: Int
        let marked: String
    }

    private struct Pager {
        let controller: FusionInputController
        let host: RecordingClient
        let press: (String, NSEvent.ModifierFlags) throws -> Bool

        func composition() throws -> Composition { try XCTUnwrap(controller.panel?.visibleComposition) }
        func layout() throws -> CandidateLayout { try XCTUnwrap(controller.panel?.visibleLayout) }
        func position() throws -> Position {
            let layout = try layout()
            return Position(page: layout.page.index, subpage: layout.subpage, marked: host.markedText)
        }

        /// Press a key that must stay in the composition and return where it leads.
        func page(_ characters: String) throws -> Position {
            XCTAssertTrue(try press(characters, "<>".contains(characters) ? .shift : []), characters)
            XCTAssertTrue(host.insertionRanges.isEmpty, "翻页不上屏：\(characters)")
            return try position()
        }
    }

    private static let left = "\u{f702}", right = "\u{f703}", pageUp = "\u{f72c}", pageDown = "\u{f72d}"
    private static let start = Position(page: 0, subpage: 0, marked: "nihongo")

    /// A composition in a narrow window with large candidates, so `nihongo` has
    /// several subpages on the first page of the session.
    private func withPager(typing keys: String = "nihongo", _ change: (inout Settings) -> Void = { _ in },
                           _ test: (Pager) throws -> Void) throws {
        try withController { controller, host in
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 228, height: 768) }) }
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            var settings = runtime.settings
            settings.candidateSize = .extraLarge
            change(&settings)
            runtime.save(settings)
            let codes = [Self.left: kVK_LeftArrow, Self.right: kVK_RightArrow, Self.pageUp: kVK_PageUp,
                         Self.pageDown: kVK_PageDown, "<": kVK_ANSI_Comma, ">": kVK_ANSI_Period,
                         "-": kVK_ANSI_Minus, "=": kVK_ANSI_Equal]
            let pager = Pager(controller: controller, host: host) { characters, modifiers in
                let code = try XCTUnwrap(codes[characters], characters)
                return try self.key(characters, controller, host, modifiers: modifiers, keyCode: UInt16(code))
            }
            try type(keys, controller, host)
            XCTAssertEqual(host.markedText, keys)
            try test(pager)
        }
    }

    /// The last subpage of the first session page, then the second session page.
    private func turnToSecondPage(_ pager: Pager) throws -> (last: Position, second: Position) {
        XCTAssertGreaterThan(try pager.layout().subpageCount, 1)
        var last = try pager.position()
        while true {
            let next = try pager.page(Self.pageDown)
            guard next.page == 0 else { return (last, next) }
            guard next.subpage == last.subpage + 1 else {
                XCTFail("没有翻到下一个子页")
                return (last, next)
            }
            last = next
        }
    }

    func testMinusReturnsToTheFirstSubpageBeforeItIsALongVowel() throws {
        try withPager { pager in
            XCTAssertEqual(try pager.position(), Self.start)
            // The session is on its first page all along; only the window knows
            // that there is a page to go back to.
            XCTAssertEqual(try pager.page("="), Position(page: 0, subpage: 1, marked: "nihongo"))
            XCTAssertFalse(try pager.composition().page.hasPrevious)
            XCTAssertEqual(try pager.page("-"), Self.start, "先回到第 1 个子页")
            XCTAssertEqual(try pager.page("-").marked, "nihongo-", "再按一次才是长音")
        }
    }

    func testMinusAndEqualCrossSessionPages() throws {
        try withPager { pager in
            let (last, second) = try turnToSecondPage(pager)
            XCTAssertEqual(second, Position(page: 1, subpage: 0, marked: "nihongo"))
            XCTAssertEqual(try pager.page("-"), last, "回到上一会话页的最后一个子页")
            XCTAssertEqual(try pager.page("="), second)
        }
    }

    func testLongVowelsWorkByDefault() throws {
        try withPager(typing: "ko-hi-") { pager in
            XCTAssertTrue(pager.host.insertionRanges.isEmpty)
            XCTAssertTrue(try pager.composition().candidates.contains { $0.text == "コーヒー" })
        }
    }

    func testMinusKeepsTheFirstPageWithJapaneseOff() throws {
        try withPager({ $0.japanese = false }) { pager in
            let start = try pager.position()
            XCTAssertEqual(try pager.page("-"), start)
        }
    }

    func testArrowsOffKeepThePageAndPageKeysStillWork() throws {
        try withPager({ $0.pagingArrows = false }) { pager in
            let (last, second) = try turnToSecondPage(pager)
            for here in [second, last] {
                if here == last { XCTAssertEqual(try pager.page("-"), last) }
                XCTAssertEqual(try pager.page(Self.left), here, "方向键关掉后保留当前页")
                XCTAssertEqual(try pager.page(Self.right), here, "方向键关掉后保留当前页")
            }
            for (previous, next) in [(Self.pageUp, Self.pageDown), ("<", ">"), ("-", "=")] {
                XCTAssertEqual(try pager.page(next), second, next)
                XCTAssertEqual(try pager.page(previous), last, previous)
            }
        }
    }

    func testMinusAndEqualOffTypeTheirCharacters() throws {
        try checkCharacters(off: { $0.pagingMinusEqual = false }, others: [(Self.left, Self.right), ("<", ">")]) { pager in
            XCTAssertEqual(try pager.page("-"), Position(page: 0, subpage: 0, marked: "nihongo-"), "减号是长音")
        }
        // "=" has no Chinese form, so only always fullwidth changes it.
        try checkCommits("=", "=") { $0.pagingMinusEqual = false }
        try checkCommits("=", "＝") {
            $0.pagingMinusEqual = false
            $0.punctuation = .alwaysFullwidth
        }
    }

    func testBracketsOffCommitTheFirstCandidateAndPunctuation() throws {
        try checkCharacters(off: { $0.pagingBrackets = false }, others: [(Self.left, Self.right), ("-", "=")])
        try checkCommits("<", "《") { $0.pagingBrackets = false }
        try checkCommits(">", "》") { $0.pagingBrackets = false }
    }

    /// With one group off, the other groups and PageUp/PageDown page as before.
    private func checkCharacters(off: (inout Settings) -> Void, others: [(String, String)],
                                 then: (Pager) throws -> Void = { _ in }) throws {
        try withPager(off) { pager in
            let (last, second) = try turnToSecondPage(pager)
            for (previous, next) in others + [(Self.pageUp, Self.pageDown)] {
                XCTAssertEqual(try pager.page(previous), last, previous)
                XCTAssertEqual(try pager.page(next), second, next)
            }
            try then(pager)
        }
    }

    /// A key that no longer pages commits the first candidate shown, on the
    /// first page, the second subpage and the second session page.
    private func checkCommits(_ characters: String, _ punctuation: String, off: (inout Settings) -> Void) throws {
        for turns in ["", "subpage", "page"] {
            try withPager(off) { pager in
                if turns == "subpage" { XCTAssertEqual(try pager.page(Self.pageDown).subpage, 1) }
                if turns == "page" { XCTAssertEqual(try turnToSecondPage(pager).second.page, 1) }
                let composition = try pager.composition()
                let first = composition.candidates[try pager.layout().range.lowerBound]
                let rest = String(decoding: composition.remaining.utf8.dropFirst(first.coveredKeys), as: UTF8.self)
                XCTAssertTrue(try pager.press(characters, characters == "=" ? [] : .shift))
                XCTAssertEqual(pager.host.text, first.text + rest + punctuation, "\(characters) \(turns)")
                XCTAssertEqual(pager.host.markedText, "")
            }
        }
    }
}
