import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class TrialGuideTests: XCTestCase {
    private func fullDictionary() throws -> URL {
        guard let path = ProcessInfo.processInfo.environment["FUSION_IME_FULL_DICT"], !path.isEmpty else {
            throw XCTSkip("Set FUSION_IME_FULL_DICT to test the trial guide with the full dictionary.")
        }
        return URL(fileURLWithPath: path, isDirectory: true)
    }

    func testCandidateExamplesWithFullDictionary() throws {
        let dictionary = try fullDictionary()
        for scheme in TrialGuide.Scheme.allCases {
            var settings = AppPreferences.defaults
            settings.scheme = scheme.rawValue
            settings.incognito = true
            let harness = Harness(dictionary: dictionary, settings: settings)
            XCTAssertFalse(harness.typing.dictionaryFailed, dictionary.path)

            let examples = scheme.examples.map(\.steps) + (TrialGuide.japanese + [TrialGuide.english]).map { [$0] }
            for steps in examples {
                harness.reset()
                for input in steps {
                    let before = harness.host.text
                    harness.type(input.keys)
                    let candidates = harness.candidates.prefix(3)
                    let label = "\(scheme.rawValue) \(input.keys) → \(input.result)"
                    let rank = try XCTUnwrap(candidates.firstIndex {
                        $0.text == input.result && $0.coveredKeys == input.keys.utf8.count
                    }, "\(label), actual: \(candidates.map(\.text))")
                    print("\(label) #\(rank + 1)")
                    if rank == 0 { harness.press(.space) }
                    else { harness.send(.select(rank)) }
                    XCTAssertEqual(harness.host.text, before + input.result, label)
                }
            }
        }
    }

    func testDirectEnglishPunctuationAndCandidateActions() throws {
        let dictionary = try fullDictionary()
        var settings = AppPreferences.defaults
        settings.incognito = true
        let harness = Harness(dictionary: dictionary, settings: settings)
        XCTAssertFalse(harness.typing.dictionaryFailed, dictionary.path)

        harness.press(.english)
        harness.type(TrialGuide.directEnglish.keys)
        XCTAssertEqual(harness.host.text, TrialGuide.directEnglish.result)
        XCTAssertTrue(harness.candidates.isEmpty)
        harness.press(.english)
        harness.reset()

        for (index, comma) in TrialGuide.commaCycle.enumerated() {
            harness.send(.key(Key(character: ","), 1 + Double(index) * 0.1))
            XCTAssertEqual(harness.host.text, comma)
        }
        let size = KeyboardLayout.fittingSize(width: 402, compactHeight: false)
        let layout = KeyboardLayout(size: size, state: harness.keys, english: false, globe: true,
                                    returnTitle: "", comma: "，")
        let comma = try XCTUnwrap(layout.keys.first { $0.key == .comma })
        let choice = try XCTUnwrap(layout.punctuationChoices(for: comma, english: false).first {
            $0.label == TrialGuide.longPressPunctuation
        })
        harness.reset()
        harness.press(choice.key)
        XCTAssertEqual(harness.host.text, TrialGuide.longPressPunctuation)

        harness.reset()
        harness.type(TrialGuide.japaneseFilterExample.keys)
        let bar = BarLayout(width: size.width, hasCandidates: !harness.candidates.isEmpty, overlay: .keys)
        XCTAssertEqual(bar.expand?.action, .expand)
        let panel = CandidatePanelLayout(area: layout.keyArea, selected: .auto, active: true,
                                         japanese: true, english: true)
        XCTAssertEqual(panel.filters.map(\.title), TrialGuide.filters)
        for language in [Language.chinese, .japanese, .english, .auto] {
            harness.send(.filter(language))
            XCTAssertEqual(harness.typing.composition?.forcedLanguage, language)
            XCTAssertFalse(harness.candidates.isEmpty)
            if language != .auto {
                XCTAssertTrue(harness.candidates.allSatisfy { $0.language == language })
            }
            if language == .japanese {
                XCTAssertEqual(harness.candidates.first?.text, TrialGuide.japaneseFilterExample.result)
            }
        }
    }
}
