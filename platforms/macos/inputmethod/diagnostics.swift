import AppKit
import CoreGraphics
import CoreText
import Foundation
import FusionKit
import ImageIO
import UniformTypeIdentifiers

enum Diagnostics {
    struct Failure: Error, CustomStringConvertible {
        let description: String
        init(_ description: String) { self.description = description }
    }

    private static let cases = [
        ("quanpin", "zhongguo", "中国"),
        ("quanpin", "nihongo", "日本語"),
        ("quanpin", "tsunami", "津波"),
        ("xiaohe", "xnhe", ""),
    ]

    private static func replay(_ keys: String, session: Session,
                               context: InputContext = InputContext(before: ""),
                               durations: ((UInt64) -> Void)? = nil) throws -> Composition {
        var last: Composition?
        for scalar in keys.unicodeScalars {
            let start = DispatchTime.now().uptimeNanoseconds
            guard let key = Key(characters: String(scalar), ignoringModifiers: nil) else {
                throw Failure("自检键无法转换")
            }
            let result = try session.key(key, context: context)
            if let durations {
                _ = CandidateRenderer.layout(result, size: .medium, maxWidth: 1120)
                durations(DispatchTime.now().uptimeNanoseconds - start)
            }
            guard result.handled else { throw Failure("自检按键未消费") }
            last = result
        }
        guard let last else { throw Failure("自检输入为空") }
        return last
    }

    private static func settings(scheme: String) -> Settings {
        var settings = Settings()
        settings.scheme = scheme
        return settings
    }

    static func selfTest(dictionary: URL, benchmark: Bool) throws {
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        try selfTest(engine: engine, dictionary: dictionary, benchmark: benchmark)
    }

    static func bundledSelfTest() throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        let runtime = try InputMethodRuntime(file: file, log: {
            FileHandle.standardError.write(Data("\($0.rawValue)\n".utf8))
        })
        guard let location = runtime.dictionaryLocation, location.source == .bundle else {
            throw Failure("需要从 App 内加载词典，实际来源为\(runtime.dictionaryLocation?.source.rawValue ?? "无")")
        }
        print("词典来源：\(location.source.rawValue)（\(location.directory.path)）")
        try selfTest(engine: runtime.engine, dictionary: location.directory, benchmark: false)
    }

    private static func selfTest(engine: Engine, dictionary: URL, benchmark: Bool) throws {
        let session = try engine.makeSession()
        let context = InputContext(before: "", allowLearning: false)
        for (scheme, keys, expected) in cases {
            try engine.update(settings(scheme: scheme))
            try session.clear()
            let result = try replay(keys, session: session)
            guard result.remaining == keys, !result.candidates.isEmpty else {
                throw Failure("\(scheme) \(keys) 没有生成候选")
            }
            print("\(scheme) \(keys): \(result.candidates.map(\.text).joined(separator: " / "))")
            if !expected.isEmpty {
                guard let index = result.candidates.prefix(3).firstIndex(where: {
                    $0.text == expected && $0.coveredKeys == result.remaining.utf8.count
                }), try session.select(index, context: context).commit == expected else {
                    throw Failure("\(keys) 的前三项无法上屏「\(expected)」")
                }
            } else {
                try selectXiaoHe(from: result, session: session, context: context)
                print("xiaohe xnhe 分步上屏: 小和")
            }
        }

        try engine.update(Settings())
        try checkCandidateLayout(session)
        _ = try longCandidate()
        try checkSessionFeatures(engine, session: session)
        try checkPrediction(engine, session: session)
        try checkMemory(dictionary)
        try checkMemoryStatus(dictionary, benchmark: benchmark)
        try checkCompositionLimit(session)
        try checkMemoryMaintenance(dictionary)
        try checkAuxiliary(dictionary, benchmark: benchmark)
        try checkShapeCodes(dictionary, benchmark: benchmark)

        if benchmark {
            var samples: [UInt64] = []
            for (scheme, keys, _) in cases {
                try engine.update(settings(scheme: scheme))
                try session.clear()
                _ = try replay(keys, session: session)
                for _ in 0..<120 {
                    try session.clear()
                    _ = try replay(keys, session: session) { samples.append($0) }
                }
            }
            reportLatency(samples, label: "keys including layout")

            var settings = Settings()
            settings.predictAfterCommit = true
            try engine.update(settings)
            let context = InputContext(before: "", allowLearning: true)
            _ = try commitWomen(session)
            var commits: [UInt64] = []
            for _ in 0..<120 {
                try session.clear()
                _ = try replay("women", session: session, context: context)
                let start = DispatchTime.now().uptimeNanoseconds
                let result = try session.key(Key(character: " "), context: context)
                _ = CandidateRenderer.layout(result, size: .medium, maxWidth: 1120)
                commits.append(DispatchTime.now().uptimeNanoseconds - start)
            }
            reportLatency(commits, label: "prediction commits including layout")
        }
    }

    static func sampleAuxiliaryTable() -> String {
        var rows = ["字\t形码", "# M09 自造样本", "", "错\t123", "多字\tab", "笑\tqz"]
        for codePoint in 0x4e00..<(0x4e00 + 1999) {
            if let scalar = Unicode.Scalar(codePoint) { rows.append("\(scalar)\ta") }
        }
        return rows.joined(separator: "\n") + "\n"
    }

    private static func checkShapeCodes(_ dictionary: URL, benchmark: Bool) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let source = scratch.appendingPathComponent("sample")
        try Data(shapeCodeSample.utf8).write(to: source)
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        let session = try engine.makeSession()
        let context = InputContext(before: "")
        for (scheme, keys, text, radical, xiaohe) in [
            ("quanpin", "wo", "我", "g", "jk/qx"), ("xiaohe", "ui", "是", "r", "jk"),
        ] {
            var config = settings(scheme: scheme)
            config.auxiliary = true
            config.showShapeCodes = true
            try engine.update(config)
            try session.clear()
            try checkFirstNote(try replay(keys, session: session), text: text, note: radical)

            config.auxiliaryScheme = .xiaohe
            try engine.update(config)
            let report = try engine.importAuxiliary(from: source, to: scratch.appendingPathComponent("aux_xiaohe.tsv"))
            guard report.error == nil else { throw Failure("显示形码自检导入样本失败") }
            try checkFirstNote(try session.refresh(context: context), text: text, note: xiaohe)

            config.showShapeCodes = false
            try engine.update(config)
            try checkFirstNote(try session.refresh(context: context), text: text, note: "")
            print("显示形码自检通过（\(scheme) \(keys) → \(text)：\(radical) → \(xiaohe) → 空注释）")

            if benchmark {
                for show in [false, true] {
                    config.showShapeCodes = show
                    try engine.update(config)
                    var samples: [UInt64] = []
                    for _ in 0..<120 {
                        try session.clear()
                        _ = try replay(keys, session: session) { samples.append($0) }
                    }
                    reportLatency(samples, label: "\(scheme) keys including layout, shape codes \(show ? "on" : "off")")
                }
            }
        }
    }

    private static var shapeCodeSample: String {
        sampleAuxiliaryTable() + "我\tjk\n我\tqx\n是\tjk\n"
    }

    private static func checkFirstNote(_ composition: Composition, text: String, note: String) throws {
        guard let candidate = composition.candidates.first, candidate.language == .chinese,
              candidate.text == text, candidate.note == note else {
            throw Failure("首选应为「\(text)」，注释应为「\(note)」，实际注释为「\(composition.candidates.first?.note ?? "")」")
        }
    }

    private static func checkAuxiliary(_ dictionary: URL, benchmark: Bool) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        let source = scratch.appendingPathComponent("sample")
        try Data(sampleAuxiliaryTable().utf8).write(to: source)
        let runtime = try InputMethodRuntime(file: file, dictionary: dictionary)
        let report = try runtime.importAuxiliary(from: source)
        guard report.error == nil, report.characters == 2000, report.skipped == 5,
              try runtime.engine.auxiliarySource() == .off else {
            throw Failure("小鹤形自检导入失败或改变了当前方案")
        }
        var config = settings(scheme: "xiaohe")
        config.auxiliary = true
        config.auxiliaryScheme = .xiaohe
        runtime.save(config)
        let session = try runtime.makeSession()
        let baseline = try replay("xn", session: session)
        try session.clear()
        let shaped = try replay("xnqz", session: session)
        guard try runtime.engine.auxiliarySource() == .xiaohe, baseline.candidates.first?.text != "笑",
              shaped.candidates.first?.text == "笑", shaped.commit.isEmpty, shaped.remaining == "xnqz" else {
            throw Failure("小鹤双拼 + 小鹤形未将「笑」提到第一")
        }
        if benchmark {
            var samples: [UInt64] = []
            for _ in 0..<120 {
                try session.clear()
                _ = try replay("xn", session: session)
                _ = try replay("qz", session: session) { samples.append($0) }
            }
            reportLatency(samples, label: "Xiaohe shape keys including layout")
        }
        try manager.removeItem(at: runtime.auxiliaryFile)
        let restarted = try InputMethodRuntime(file: file, dictionary: dictionary)
        guard try restarted.engine.auxiliarySource() == .radicalFallback else {
            throw Failure("删除小鹤形码表后重启未回退部首")
        }
        print("小鹤形自检通过（导入 \(report.characters) 字，xnqz → 笑，删除后重启回退部首）")
    }

    private static func selectXiaoHe(from result: Composition, session: Session, context: InputContext,
                                      first: String = "小") throws {
        guard let index = result.candidates.firstIndex(where: { $0.text == first && $0.coveredKeys == 2 }) else {
            throw Failure("小鹤 xnhe 缺少分步候选「\(first)」")
        }
        let partial = try session.select(index, context: context)
        guard partial.selected == first, partial.remaining == "he",
              let next = partial.candidates.firstIndex(where: { $0.text == "和" }),
              try session.select(next, context: context).commit == first + "和" else {
            throw Failure("小鹤 xnhe 无法分步上屏「\(first)和」")
        }
    }

    private static func checkMemory(_ dictionary: URL) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let journal = scratch.appendingPathComponent("memory.log")
        var config = settings(scheme: "xiaohe")
        func makeEngine() throws -> Engine {
            let engine = try Engine(settings: config)
            try engine.attachDictionaries(at: dictionary)
            try engine.setMemoryFile(journal)
            return engine
        }
        let context = InputContext(before: "", allowLearning: true)
        let baseline: [Candidate]
        do {
            let session = try makeEngine().makeSession()
            var initial = try replay("xnhe", session: session, context: context)
            // The small Chinese fixture already synthesizes 小和 as its first
            // candidate. Seed a different preference to make the rank change visible.
            if initial.candidates.first?.text == "小和" {
                try selectXiaoHe(from: initial, session: session, context: context, first: "笑")
                try session.clear()
                initial = try replay("xnhe", session: session, context: context)
            }
            baseline = initial.candidates
            try selectXiaoHe(from: initial, session: session, context: context)
        }
        let restored = try makeEngine()
        let session = try restored.makeSession()
        let learned = try replay("xnhe", session: session, context: context)
        guard let learnedIndex = learned.candidates.prefix(3).firstIndex(where: { $0.text == "小和" }),
              learned.candidates != baseline else {
            throw Failure("重建引擎后未恢复「小和」的选词排序")
        }
        let layout = CandidateRenderer.layout(learned, size: .medium, maxWidth: 64, subpage: learnedIndex)
        guard layout.range.lowerBound == learnedIndex,
              case let .session(delete, _) = try layout.action(for: Key(character: "1", modifiers: [.control, .shift]), session: session) else {
            throw Failure("「小和」未显示在删除快捷键对应的编号")
        }
        let deletion = try session.key(delete, context: context)
        guard deletion.handled, deletion.candidates == baseline else {
            throw Failure("Ctrl+Shift+1 没有恢复基础排序")
        }
        let saved = try Data(contentsOf: journal)
        config.incognito = true
        try restored.update(config)
        try selectXiaoHe(from: deletion, session: session, context: context)
        guard try Data(contentsOf: journal) == saved,
              try replay("xnhe", session: session, context: context).candidates == baseline else {
            throw Failure("无痕选词改变了记忆文件或排序")
        }
        print("用户词库自检通过（重载「小和」、删除恢复基础排序、无痕不写文件）")
    }

    private static func reportLatency(_ samples: [UInt64], label: String) {
        let sorted = samples.sorted()
        let percentiles = [0.50, 0.95].map { percentile in
            Double(sorted[Int(ceil(Double(sorted.count) * percentile)) - 1]) / 1_000_000
        }
        print(String(format: "%d %@: P50 %.3f ms, P95 %.3f ms",
                     samples.count, label, percentiles[0], percentiles[1]))
    }

    private static let longReadingKeys = String(repeating: "zhongguo", count: 15) + "nihongo"

    private static func checkCompositionLimit(_ session: Session) throws {
        try session.clear()
        let nearLimit = try replay(longReadingKeys, session: session)
        let full = try session.key(Key(character: "a"))
        let ignored = try session.key(Key(character: "z"))
        let shortened = try session.key(Key(.backspace))
        guard !nearLimit.isCompositionFull, full.isCompositionFull, ignored.isCompositionFull,
              ignored.handled, ignored.commit.isEmpty, ignored.remaining == full.remaining,
              !shortened.isCompositionFull, shortened.remaining == nearLimit.remaining else {
            throw Failure("组字区达到 128 键、拦截超出上限的按键或退格恢复失败")
        }
        print("组字长度自检通过（128 键已满，额外按键已消费，退格后恢复）")
    }

    static func growLearningJournal(_ journal: URL, using session: Session) throws -> Int {
        // Allow for the journal header and a small existing snapshot when growing it again.
        let target = 260 * 1024
        let context = InputContext(before: "", allowLearning: true)
        for _ in 0..<100 {
            for _ in 0..<100 {
                let result = try replay("wo", session: session, context: context)
                guard let index = result.candidates.firstIndex(where: { $0.text == "我" && $0.coveredKeys == 2 }),
                      try session.select(index, context: context).commit == "我" else {
                    throw Failure("整理自检无法反复上屏「我」")
                }
            }
            let bytes = try FileManager.default.attributesOfItem(atPath: journal.path)[.size] as? Int ?? 0
            if bytes >= target { return bytes }
        }
        throw Failure("选词学习日志未达到整理门槛")
    }

    private static func checkMemoryMaintenance(_ dictionary: URL) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let journal = scratch.appendingPathComponent("memory.log")
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        try engine.setMemoryFile(journal)
        let before = try growLearningJournal(journal, using: engine.makeSession())
        guard try engine.maintainMemory() else { throw Failure("空闲维护未发布快照") }
        let after = try Data(contentsOf: journal).count
        guard after < before, try !engine.maintainMemory() else { throw Failure("整理后的日志大小或状态不符") }
        let restored = try Engine()
        try restored.setMemoryFile(journal)
        guard try restored.memoryStatus().entries > 0 else { throw Failure("快照未保留学习记录") }
        print("学习记录整理自检通过（\(before) → \(after) 字节，重载保留学习记录）")
    }

    private static func checkMemoryStatus(_ dictionary: URL, benchmark: Bool) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let support = scratch.appendingPathComponent("support", isDirectory: true)
        try manager.createDirectory(at: support, withIntermediateDirectories: true)
        defer {
            try? manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: support.path)
            try? manager.removeItem(at: scratch)
        }
        let engine = try Engine(settings: settings(scheme: "xiaohe"))
        try engine.attachDictionaries(at: dictionary)
        let journal = support.appendingPathComponent("memory.log")
        try engine.setMemoryFile(journal)
        let session = try engine.makeSession()
        _ = try session.takeMemoryStatusChanged()
        let context = InputContext(before: "", allowLearning: true)
        try manager.setAttributes([.posixPermissions: 0o500], ofItemAtPath: support.path)
        let composing = try replay("xnhe", session: session, context: context)
        try selectXiaoHe(from: composing, session: session, context: context)
        guard try session.takeMemoryStatusChanged(), try !session.takeMemoryStatusChanged(),
              try engine.memoryStatus().lastError?.reason == "没有访问权限或文件为只读" else {
            throw Failure("只读目录未产生预期的存盘状态")
        }
        try manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: support.path)
        guard try engine.retryMemory() == nil, try session.takeMemoryStatusChanged(),
              try engine.memoryStatus().lastError == nil else {
            throw Failure("权限恢复后重试失败")
        }
        let restored = try Engine()
        try restored.setMemoryFile(journal)
        guard try restored.memoryStatus().entries > 0 else { throw Failure("重试后未写回学习记录") }
        print("词库状态自检通过（只读时上屏、一次性通知、恢复后重试补写）")

        let tsv = scratch.appendingPathComponent("mixed.tsv")
        let header = "# fusion-ime-memory-tsv\t1\nkind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\n"
        let row = "app\t\t\t\t\t1\t1\t\"zh\"\t\"m07-self-test\"\t\n"
        try Data((header + row + "wrong column count\n").utf8).write(to: tsv)
        let report = try engine.importMemoryReport(from: tsv)
        guard report.error == nil, report.added == 1, report.merged == 0, report.skipped == 1,
              report.firstIssue?.line == 4 else {
            throw Failure("混合 TSV 的导入报告不符")
        }
        print("词库导入自检通过（新增 \(report.added) 条，合并 \(report.merged) 条，跳过 \(report.skipped) 条，首处异常第 4 行）")

        if benchmark {
            _ = try session.takeMemoryStatusChanged()
            var samples: [UInt64] = []
            for _ in 0..<120 {
                try session.clear()
                for scalar in "xnhe".unicodeScalars {
                    _ = try session.key(Key(character: scalar))
                    let start = DispatchTime.now().uptimeNanoseconds
                    if try session.takeMemoryStatusChanged() { _ = try engine.memoryStatus() }
                    samples.append(DispatchTime.now().uptimeNanoseconds - start)
                }
            }
            let sorted = samples.sorted()
            print(String(format: "%d memory status checks: P50 %.3f µs, P95 %.3f µs", sorted.count,
                         Double(sorted[sorted.count / 2 - 1]) / 1000, Double(sorted[sorted.count * 95 / 100 - 1]) / 1000))
        }
    }

    private static func commitWomen(_ session: Session) throws -> Composition {
        try session.clear()
        let context = InputContext(before: "", allowLearning: true)
        _ = try replay("women", session: session, context: context)
        let result = try session.key(Key(character: " "), context: context)
        guard result.handled, result.commit == "我们", !result.isActive else {
            throw Failure("women + 空格未上屏「我们」")
        }
        return result
    }

    private static func checkPrediction(_ engine: Engine, session: Session) throws {
        var settings = Settings()
        try engine.update(settings)
        let disabled = try commitWomen(session)
        guard !disabled.isPredicting, disabled.candidates.isEmpty else {
            throw Failure("关闭上屏后联想时出现了联想")
        }
        settings.predictAfterCommit = true
        try engine.update(settings)
        let prediction = try commitWomen(session)
        let narrow = CandidateRenderer.layout(prediction, size: .extraLarge, maxWidth: 175)
        guard prediction.isPredicting, let first = prediction.candidates.first,
              narrow.pageLabel == nil, narrow.range == prediction.candidates.indices,
              (narrow.cells.last?.frame.maxX ?? 0) <= narrow.size.width,
              (0..<narrow.cells.count).allSatisfy({ narrow.candidateIndex(forSlot: $0) == $0 }),
              case .session(Key(.right), _) = try narrow.action(for: Key(.right), session: session),
              case .session(Key(character: " "), _) = try narrow.action(for: Key(character: " "), session: session),
              try session.key(Key(character: "1"), context: InputContext(before: "我们", allowLearning: true))
                  .commit == first.text else {
            throw Failure("上屏后联想、单页布局或数字键选择失败")
        }
        print("上屏后联想自检通过（开关及数字键选词）")
    }

    private static func checkSessionFeatures(_ engine: Engine, session: Session) throws {
        var settings = Settings()
        settings.japanese = false
        try engine.update(settings)
        try session.clear()
        // M18b: with Japanese and shape codes off the window keeps one line.
        for keys in ["arubaito", "uju"] {
            let page = try replay(keys, session: session)
            guard !settings.candidateNotesPossible, page.candidates.allSatisfy({ $0.note.isEmpty }),
                  !CandidateRenderer.layout(page, size: .medium, maxWidth: 1440).twoLines else {
                throw Failure("关闭日语和形码后候选仍带注释")
            }
            try session.clear()
        }
        let result = try replay("nihongo", session: session)
        guard result.candidates.allSatisfy({ $0.language != .japanese && $0.note.isEmpty }) else {
            throw Failure("关闭日语后仍有日语候选或注释")
        }
        guard try session.setEnglishMode(true).commit == "nihongo" else {
            throw Failure("切换纯英文时未原样上屏")
        }
        for key in [Key(character: "a"), Key(character: ","), Key(character: ".", modifiers: .control), Key(.tab)] {
            guard try !session.key(key).handled else { throw Failure("纯英文模式消费了宿主按键") }
        }
        _ = try session.setEnglishMode(false)
        print("关闭日语与纯英文透传自检通过")
    }

    private static func checkCandidateLayout(_ session: Session) throws {
        func layout(_ composition: Composition, subpage: Int = 0, retainedWidth: CGFloat = 0) -> CandidateLayout {
            CandidateRenderer.layout(composition, size: .extraLarge, maxWidth: 220,
                                     retainedWidth: retainedWidth, subpage: subpage)
        }
        let result = try replay("nihongo", session: session)
        let first = layout(result)
        guard first.subpageCount > 1, first.pageLabel == "1·1",
              case .showSubpage(1) = try first.action(for: Key(.right), session: session),
              case .showSubpage(1) = try first.action(for: Key(character: "="), session: session),
              case .session(Key(character: "-"), _) = try first.action(for: Key(character: "-"), session: session),
              case .session(let hidden, _) = try first.action(for: Key(character: "9"), session: session),
              try session.key(hidden).commit.isEmpty else { throw Failure("候选窗未按宽度拆页") }
        let pages = (0..<first.subpageCount).map { layout(result, subpage: $0, retainedWidth: first.size.width) }
        guard pages.flatMap({ $0.range }) == Array(result.candidates.indices),
              pages.allSatisfy({ $0.size.width >= first.size.width && $0.size.width <= 220 }) else {
            throw Failure("候选窗拆页遗漏候选或宽度不正确")
        }
        for page in pages {
            for (index, cell) in zip(page.range, page.cells) {
                guard page.candidateIndex(forSlot: index - page.range.lowerBound) == index,
                      cell.frame.maxX <= page.size.width,
                      cell.textScale == 1,
                      CTLineGetStringRange(cell.text).length == result.candidates[index].text.utf16.count else {
                    throw Failure("候选正文未完整绘制或选字索引不一致")
                }
            }
        }
        let second = pages[1]
        guard let last = pages.last,
              case .showSubpage(0) = try second.action(for: Key(.pageUp), session: session),
              case .showSubpage(0) = try second.action(for: Key(character: "-"), session: session),
              case .session(let nextKey, 0) = try last.action(for: Key(.pageDown), session: session) else {
            throw Failure("候选窗未正确切到会话下一页")
        }
        let coreSecond = try session.key(nextKey)
        guard coreSecond.page.index == 1,
              case .session(let previousKey, let target) = try layout(coreSecond).action(for: Key(.left), session: session),
              target == Int.max,
              layout(try session.key(previousKey), subpage: target).range == last.range else {
            throw Failure("候选窗返回上一页时未定位到末尾")
        }
        let index = second.range.lowerBound
        let candidate = result.candidates[index]
        for key in [Key(character: "1"), Key(character: " ")] {
            guard case .session(let translated, _) = try second.action(for: key, session: session) else {
                throw Failure("候选窗未映射数字键或空格")
            }
            try session.clear()
            _ = try replay("nihongo", session: session)
            let selection = try session.key(translated)
            guard selection.commit == candidate.text || selection.selected == candidate.text else {
                throw Failure("候选窗上屏文字和显示不一致")
            }
        }
        try session.clear()
        let reopened = try replay("nihongo", session: session)
        let shown = reopened.candidates[index]
        let edit = try session.punctuation(Key(character: ","), context: InputContext(), repeatMode: .track,
                                           displayedFirst: (index, reopened))
        let tail = String(decoding: reopened.remaining.utf8.dropFirst(shown.coveredKeys), as: UTF8.self)
        guard !edit.composition.isActive,
              edit.composition.commit == shown.text + tail + edit.suffix,
              !edit.suffix.isEmpty else {
            throw Failure("拆页后标点键未上屏显示页首项")
        }
    }

    static func screenshots(dictionary: URL, output: URL) throws {
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        let session = try engine.makeSession()
        let japanese = try replay("nihongo", session: session)
        guard japanese.candidates.contains(where: \.needsKanaNote) else { throw Failure("截图缺少假名注音") }
        try session.clear()
        let loanword = try replay("arubaito", session: session)
        guard loanword.candidates.contains(where: { !$0.annotation.isEmpty && $0.note == $0.annotation }) else {
            throw Failure("截图缺少外来语注释")
        }
        try session.clear()
        try engine.update(settings(scheme: "xiaohe"))
        let mixed = try replay("xnku", session: session)
        let second = try session.key(Key(.right))
        guard second.page.index == 1 else { throw Failure("截图未翻到第 2 页") }
        var forced = second
        for _ in 0..<3 where forced.forcedLanguage != .japanese {
            forced = try session.key(Key(.tab))
        }
        guard forced.forcedLanguage == .japanese, !forced.candidates.isEmpty,
              forced.candidates.allSatisfy({ $0.language == .japanese }) else {
            throw Failure("截图未进入只看日语状态")
        }
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for dark in [false, true] {
            let appearance = dark ? "dark" : "light"
            for size in CandidateSize.allCases {
                try capture(mixed, size: size, dark: dark, to: output.appendingPathComponent("\(appearance)-\(size.rawValue).png"))
            }
        }
        try capture(japanese, size: .medium, dark: false, to: output.appendingPathComponent("kana-note.png"))
        try capture(second, size: .medium, dark: true, to: output.appendingPathComponent("page-2.png"))
        try capture(forced, size: .medium, dark: false, to: output.appendingPathComponent("tab-japanese.png"))
        try capture(loanword, size: .medium, dark: true, to: output.appendingPathComponent("loanword-note.png"))
        print("已生成 12 张候选窗 PNG")
    }

    static func candidateFixScreenshots(dictionary: URL, output: URL) throws {
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        let loanword = try replay("arubaito", session: engine.makeSession())
        guard loanword.candidates.first(where: { $0.text == "Arbeit" })?.note == "〔德〕" else {
            throw Failure("截图缺少去重后的德语标签")
        }
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        try capture(loanword, size: .medium, dark: false, to: output.appendingPathComponent("arubaito-light.png"))
        try capture(loanword, size: .medium, dark: true, to: output.appendingPathComponent("arubaito-dark.png"))
        try capture(loanword, size: .extraLarge, dark: false, maxWidth: 1440,
                    to: output.appendingPathComponent("arubaito-extra-large.png"))

        try capture(longCandidate(), size: .extraLarge, dark: true, to: output.appendingPathComponent("long-candidate.png"))
        print("已生成 4 张 M03 候选窗 PNG")
    }

    /// M17 / M18b: type each sequence key by key the way the panel does,
    /// carrying the previous width, and save one frame per key. The last
    /// sequence turns Japanese and shape codes off. Prints widths, heights and
    /// line counts only.
    static func widthSequenceScreenshots(dictionary: URL, output: URL) throws {
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        let sequences = [("quanpin", "nihaoshijie", true), ("xiaohe", "nihcuijp", true), ("xiaohe", "uju", true),
                         ("xiaohe", "ujuz", true), ("quanpin", "nihaoshijie", false)]
        var frames = 0
        for (scheme, keys, japanese) in sequences {
            var config = settings(scheme: scheme)
            config.japanese = japanese
            try engine.update(config)
            let session = try engine.makeSession()
            let label = japanese ? scheme : "\(scheme)-no-notes"
            var current: CGFloat = 0
            var widths: [Int] = []
            var growOnly: [Int] = []
            var heights: [String] = []
            var lines: [String] = []
            var shrinks = 0
            for (index, scalar) in keys.unicodeScalars.enumerated() {
                guard let key = Key(characters: String(scalar), ignoringModifiers: nil) else { throw Failure("按键无法转换") }
                let composition = try session.key(key, context: InputContext(before: ""))
                let layout = CandidateRenderer.layout(composition, size: .medium, maxWidth: 1440, retainedWidth: current,
                                                      notesPossible: config.candidateNotesPossible)
                if current > 0 && layout.size.width < current { shrinks += 1 }
                current = layout.size.width
                heights.append(String(Int(layout.size.height)))
                lines.append(layout.twoLines ? "2" : "1")
                widths.append(Int(current))
                growOnly.append(max(growOnly.last ?? 0, Int(current)))
                let name = "\(label)-\(keys)-\(index + 1)-\(keys.prefix(index + 1)).png"
                for dark in [false, true] where index == keys.count - 1 || !dark {
                    try capture(composition, layout: layout, dark: dark,
                                to: output.appendingPathComponent(dark ? name.replacingOccurrences(of: ".png", with: "-dark.png") : name))
                    frames += 1
                }
            }
            print("\(label) \(keys)：逐键宽度 \(widths.map(String.init).joined(separator: " → "))，缩回 \(shrinks) 次")
            print("  只增不减时：\(growOnly.map(String.init).joined(separator: " → "))")
            print("  每键高度：\(heights.joined(separator: " → "))")
            print("  每键行数：\(lines.joined(separator: " → "))")
        }
        print("已生成 \(frames) 张逐键候选窗 PNG")
    }

    static func modeHintScreenshots(output: URL) throws {
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for dark in [false, true] {
            for english in [false, true] {
                let label = english ? "english" : "fusion"
                let mode: ModeHint = english ? .english : .fusion
                let appearance = dark ? "dark" : "light"
                let url = output.appendingPathComponent("\(label)-\(appearance).png")
                try capture(size: CandidateRenderer.modeHintSize(mode, size: .medium), dark: dark, to: url) { context, palette in
                    CandidateRenderer.drawModeHint(mode, size: .medium, palette: palette, in: context)
                }
            }
        }
        print("已生成 4 张 M04 输入模式提示 PNG")
    }

    static func memoryScreenshots(dictionary: URL, output: URL) throws {
        var config = settings(scheme: "xiaohe")
        config.incognito = true
        let engine = try Engine(settings: config)
        try engine.attachDictionaries(at: dictionary)
        let composing = try replay("xnhe", session: engine.makeSession())
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for dark in [false, true] {
            let appearance = dark ? "dark" : "light"
            try capture(composing, size: .medium, dark: dark, incognito: config.incognito,
                        to: output.appendingPathComponent("incognito-\(appearance).png"))
        }
        let hints: [ModeHint] = [.incognito, .memory]
        let sizes = hints.map { CandidateRenderer.modeHintSize($0, size: .medium) }
        let gap: CGFloat = 12
        let width = sizes.reduce(0) { $0 + $1.width } + gap
        try capture(size: CGSize(width: width, height: sizes[0].height), dark: false,
                    to: output.appendingPathComponent("memory-hints.png")) { context, palette in
            CandidateRenderer.drawModeHint(.incognito, size: .medium, palette: palette, in: context)
            context.translateBy(x: sizes[0].width + gap, y: 0)
            CandidateRenderer.drawModeHint(.memory, size: .medium, palette: palette, in: context)
        }
        print("已生成 3 张 M06 用户词库 PNG")
    }

    static func memoryStatusScreenshots(dictionary: URL, output: URL) throws {
        let engine = try Engine(settings: settings(scheme: "xiaohe"))
        try engine.attachDictionaries(at: dictionary)
        let composing = try replay("xnhe", session: engine.makeSession())
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for (name, dark, incognito) in [("unsaved-light", false, false), ("unsaved-dark", true, false),
                                        ("unsaved-incognito", false, true)] {
            try capture(composing, size: .medium, dark: dark, incognito: incognito, memoryWarning: true,
                        to: output.appendingPathComponent("\(name).png"))
        }
        print("已生成 3 张 M07 词库存盘状态 PNG")
    }

    static func compositionLimitScreenshots(dictionary: URL, output: URL) throws {
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        let session = try engine.makeSession()
        let long = try replay(longReadingKeys, session: session)
        let full = try session.key(Key(character: "a"))
        guard !long.isCompositionFull, full.isCompositionFull else { throw Failure("截图未复现组字上限") }
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for (name, dark) in [("composition-full-light", false), ("composition-full-dark", true)] {
            try capture(full, size: .medium, dark: dark, maxWidth: 700, to: output.appendingPathComponent("\(name).png"))
        }
        try capture(long, size: .medium, dark: false, maxWidth: 700, to: output.appendingPathComponent("reading.png"))
        print("已生成 3 张 M08 组字上限与超长拼音 PNG")
    }

    static func auxiliaryScreenshots(dictionary: URL, output: URL) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        let catalog = scratch.appendingPathComponent("schemes.json")
        try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
        let runtime = try InputMethodRuntime(file: file, dictionary: dictionary, schemesURL: catalog)
        InputMethodRuntime.shared = runtime
        defer { InputMethodRuntime.shared = nil }
        try manager.createDirectory(at: output, withIntermediateDirectories: true)

        var config = Settings()
        for (name, scheme) in [("off", nil), ("radical", AuxiliaryScheme.radical), ("xiaohe-fallback", .xiaohe)] {
            config.auxiliary = scheme != nil
            if let scheme { config.auxiliaryScheme = scheme }
            runtime.save(config)
            for dark in [false, true] {
                let suffix = dark ? "dark" : "light"
                try captureSettings(runtime, dark: dark, to: output.appendingPathComponent("settings-\(name)-\(suffix).png"))
            }
        }
        runtime.save(Settings())
        let source = scratch.appendingPathComponent("sample")
        try Data(sampleAuxiliaryTable().utf8).write(to: source)
        let success = AuxiliaryPanels.importTable(from: source, using: runtime)
        try Data("笑\tqz\n".utf8).write(to: source)
        let failure = AuxiliaryPanels.importTable(from: source, using: runtime)
        guard success.succeeded, !failure.succeeded else { throw Failure("未复现辅助码导入成功和失败") }
        for (name, notice) in [("success", success), ("failure", failure)] {
            for dark in [false, true] {
                let suffix = dark ? "dark" : "light"
                try captureAlert(notice, dark: dark, to: output.appendingPathComponent("import-\(name)-\(suffix).png"))
            }
        }
        print("已生成 10 张辅助码设置窗口与导入提示 PNG")
    }

    static func shapeCodeScreenshots(dictionary: URL, output: URL) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        let catalog = scratch.appendingPathComponent("schemes.json")
        let source = scratch.appendingPathComponent("sample")
        try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
        // 卧 is already in the generated sample. Give the other wo regression cases sample codes too.
        try Data((shapeCodeSample + "窝\tab\n沃\tcd\n").utf8).write(to: source)
        let runtime = try InputMethodRuntime(file: file, dictionary: dictionary, schemesURL: catalog)
        let report = try runtime.importAuxiliary(from: source)
        guard report.error == nil else { throw Failure("截图样本形码表导入失败") }
        InputMethodRuntime.shared = runtime
        defer { InputMethodRuntime.shared = nil }
        try manager.createDirectory(at: output, withIntermediateDirectories: true)

        var config = Settings()
        config.auxiliary = true
        config.showShapeCodes = true
        let session = try runtime.makeSession()
        for (scheme, expected) in [(AuxiliaryScheme.radical, "g"), (.xiaohe, "jk/qx")] {
            config.auxiliaryScheme = scheme
            runtime.save(config)
            try session.clear()
            let composition = try replay("wo", session: session)
            try checkFirstNote(composition, text: "我", note: expected)
            for dark in [false, true] {
                let appearance = dark ? "dark" : "light"
                let url = output.appendingPathComponent("candidate-\(scheme.rawValue)-\(appearance).png")
                try capture(composition, size: .medium, dark: dark, to: url)
            }
        }

        config.auxiliaryScheme = .radical
        for (name, enabled, checked) in [("on", true, true), ("off", true, false), ("disabled", false, true)] {
            config.auxiliary = enabled
            config.showShapeCodes = checked
            runtime.save(config)
            let toggle = SettingsForm(runtime: runtime).showShapeCodes
            guard toggle.isEnabled == enabled, toggle.state == (checked ? .on : .off) else {
                throw Failure("截图未复现显示形码设置状态 \(name)")
            }
            for dark in [false, true] {
                let appearance = dark ? "dark" : "light"
                try captureSettings(runtime, dark: dark, to: output.appendingPathComponent("settings-\(name)-\(appearance).png"))
            }
        }
        print("已生成 10 张形码候选与设置窗口 PNG")
    }

    private static func settingsRuntime(dictionary: URL, scratch: URL) throws -> InputMethodRuntime {
        guard let catalog = Bundle.main.url(forResource: "shuangpin_schemes", withExtension: "json") else {
            throw Failure("App 内缺少双拼方案表")
        }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        var config = Settings()
        config.scheme = "xiaohe"
        config.candidateSize = .large
        config.fuzzy = ["z-zh", "c-ch", "s-sh"]
        try file.save(config)
        return try InputMethodRuntime(file: file, dictionary: dictionary, schemesURL: catalog)
    }

    /// Open the real settings window the way the menu does, while another app
    /// is in front, and check that it reaches the screen (M13).
    static func settingsWindowCheck(dictionary: URL) throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let runtime = try settingsRuntime(dictionary: dictionary, scratch: scratch)
        let app = NSApplication.shared
        app.finishLaunching()
        func pump(_ seconds: TimeInterval) {
            let deadline = Date(timeIntervalSinceNow: seconds)
            while Date() < deadline {
                if let event = app.nextEvent(matching: .any, until: Date(timeIntervalSinceNow: 0.05),
                                             inMode: .default, dequeue: true) {
                    app.sendEvent(event)
                }
            }
        }
        pump(0.2)
        let host = NSWorkspace.shared.frontmostApplication
        let form = SettingsForm.show(runtime: runtime, returningTo: host, onChange: nil)
        pump(1.5)
        let window = form.window
        let onScreen = window.isVisible && window.occlusionState.contains(.visible) && window.isOnActiveSpace
        print("设置窗口：visible=\(window.isVisible) onScreen=\(onScreen) key=\(window.isKeyWindow) "
              + "appActive=\(app.isActive) level=\(window.level.rawValue)")
        window.close()
        pump(0.3)
        guard onScreen else { throw Failure("设置窗口没有出现在屏幕上") }
        print("设置窗口检查通过")
    }

    @discardableResult
    static func settingsScreenshots(dictionary: URL, output: URL, prefix: String = "") throws -> [URL] {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let runtime = try settingsRuntime(dictionary: dictionary, scratch: scratch)
        InputMethodRuntime.shared = runtime
        defer { InputMethodRuntime.shared = nil }
        guard let controller = FusionInputController(server: nil, delegate: nil, client: nil) else {
            throw Failure("无法创建设置截图菜单")
        }
        let menu = controller.makeMenu()
        guard menu.items.allSatisfy({ !$0.hasSubmenu }) else { throw Failure("菜单里还有子菜单") }
        try manager.createDirectory(at: output, withIntermediateDirectories: true)
        var files: [URL] = []
        for dark in [false, true] {
            let suffix = dark ? "dark" : "light"
            let menuURL = output.appendingPathComponent("\(prefix)menu-\(suffix).png")
            let settingsURL = output.appendingPathComponent("\(prefix)settings-\(suffix).png")
            try captureMenu(menu, dark: dark, to: menuURL)
            try captureSettings(runtime, dark: dark, to: settingsURL)
            files += [menuURL, settingsURL]
        }
        print("已生成 4 张菜单与设置窗口 PNG")
        return files
    }

    /// M21: screenshots for the project web page, rendered off screen like the
    /// other previews: candidate windows with the full dictionary and default
    /// settings (Japanese on), the input menu and the settings window, light
    /// and dark. Nothing here shows a path, user name or learning record.
    static func websiteScreenshots(dictionary: URL, output: URL) throws {
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        let engine = try Engine()
        try engine.attachDictionaries(at: dictionary)
        let compositions = [("mixed", "xiaohe", "uju"), ("verb", "xiaohe", "pcru"), ("chinese", "quanpin", "zhongwen"),
                            ("sentence", "quanpin", "nihaoshijie"), ("loanword", "quanpin", "arubaito")]
        var files: [URL] = []
        for (name, scheme, keys) in compositions {
            let config = settings(scheme: scheme)
            try engine.update(config)
            let composition = try replay(keys, session: engine.makeSession())
            guard !composition.candidates.isEmpty else { throw Failure("\(keys) 没有候选") }
            for dark in [false, true] {
                let url = output.appendingPathComponent("macos-candidates-\(name)-\(dark ? "dark" : "light").png")
                try capture(composition, size: .medium, dark: dark, maxWidth: 1440,
                            notesPossible: config.candidateNotesPossible, to: url)
                files.append(url)
            }
        }
        files += try settingsScreenshots(dictionary: dictionary, output: output, prefix: "macos-")
        for url in files {
            try stripPNGMetadata(at: url)
            let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
            guard bytes < websiteImageLimit else { throw Failure("\(url.lastPathComponent) 超过 500 KB") }
            print("\(url.lastPathComponent)：\(bytes / 1024) KB")
        }
        print("已生成 \(files.count) 张网页截图 PNG")
    }

    static let websiteImageLimit = 500_000

    /// Keeps only the chunks needed to show a PNG (header, palette,
    /// transparency, sRGB and pixel data). ImageIO writes an eXIf chunk;
    /// text, time and other metadata chunks go too.
    static func stripPNGMetadata(at url: URL) throws {
        let data = try Data(contentsOf: url)
        let signature = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
        guard data.starts(with: signature) else { throw Failure("\(url.lastPathComponent) 不是 PNG") }
        let kept: Set<String> = ["IHDR", "PLTE", "tRNS", "sRGB", "IDAT", "IEND"]
        var stripped = signature
        var offset = data.startIndex + signature.count
        var ended = false
        while offset < data.endIndex {
            guard offset + 12 <= data.endIndex else { throw Failure("\(url.lastPathComponent) 的 PNG 块不完整") }
            let length = data[offset..<offset + 4].reduce(0) { $0 << 8 | Int($1) }
            let end = offset + 12 + length
            guard end <= data.endIndex,
                  let type = String(data: data[offset + 4..<offset + 8], encoding: .ascii) else {
                throw Failure("\(url.lastPathComponent) 的 PNG 块不完整")
            }
            if kept.contains(type) { stripped.append(data[offset..<end]) }
            offset = end
            if type == "IEND" {
                ended = true
                break
            }
        }
        guard ended else { throw Failure("\(url.lastPathComponent) 缺少 IEND") }
        try stripped.write(to: url, options: .atomic)
    }

    private static func captureSettings(_ runtime: InputMethodRuntime, dark: Bool, to url: URL) throws {
        guard let appearance = NSAppearance(named: dark ? .darkAqua : .aqua) else {
            throw Failure("无法取得截图外观")
        }
        let form = SettingsForm(runtime: runtime)
        form.window.appearance = appearance
        guard let view = form.window.contentView else { throw Failure("无法绘制设置窗口") }
        view.layoutSubtreeIfNeeded()
        try capture(size: view.bounds.size, dark: dark, to: url) { context, _ in
            appearance.performAsCurrentDrawingAppearance {
                let rect = CGRect(origin: .zero, size: view.bounds.size)
                context.addPath(CGPath(roundedRect: rect, cornerWidth: 12, cornerHeight: 12, transform: nil))
                context.clip()
                context.setFillColor(NSColor.windowBackgroundColor.cgColor)
                context.fill(rect)
                view.displayIgnoringOpacity(view.bounds, in: NSGraphicsContext(cgContext: context, flipped: false))
            }
        }
    }

    // AppKit menu tracking needs a display. Render the actual menu items into a bitmap for diagnostics.
    private static func captureMenu(_ menu: NSMenu, dark: Bool, to url: URL) throws {
        let text: [NSAttributedString.Key: Any] = [
            .font: NSFont.menuFont(ofSize: 0),
            .foregroundColor: dark ? NSColor(white: 0.96, alpha: 1) : NSColor(white: 0.12, alpha: 1),
        ]
        let rows = menu.items.map { NSAttributedString(string: $0.title, attributes: text) }
        let size = CGSize(width: ceil(rows.map { $0.size().width }.max() ?? 0) + 42,
                          height: menu.items.reduce(12) { $0 + ($1.isSeparatorItem ? 9 : 24) })
        try capture(size: size, dark: dark, to: url) { context, _ in
            let rect = CGRect(origin: .zero, size: size)
            context.addPath(CGPath(roundedRect: rect, cornerWidth: 9, cornerHeight: 9, transform: nil))
            context.setFillColor(CGColor(gray: dark ? 0.17 : 0.98, alpha: 1))
            context.fillPath()
            var y = size.height - 6
            for (item, row) in zip(menu.items, rows) {
                if item.isSeparatorItem {
                    context.setFillColor(CGColor(gray: dark ? 0.32 : 0.82, alpha: 1))
                    context.fill(CGRect(x: 9, y: y - 5, width: size.width - 18, height: 1))
                    y -= 9
                    continue
                }
                y -= 24
                func draw(_ text: NSAttributedString, x: CGFloat) {
                    let line = CTLineCreateWithAttributedString(text)
                    context.textPosition = CGPoint(x: x, y: y + 7)
                    CTLineDraw(line, context)
                }
                context.saveGState()
                if !item.isEnabled { context.setAlpha(0.45) }
                if item.state == .on { draw(NSAttributedString(string: "✓", attributes: text), x: 10) }
                draw(row, x: 28)
                context.restoreGState()
            }
        }
    }

    private static func captureAlert(_ notice: AuxiliaryImportNotice, dark: Bool, to url: URL) throws {
        guard let appearance = NSAppearance(named: dark ? .darkAqua : .aqua) else {
            throw Failure("无法取得截图外观")
        }
        let alert = notice.makeAlert()
        alert.window.appearance = appearance
        alert.layout()
        guard let view = alert.window.contentView else { throw Failure("无法绘制导入提示框") }
        try capture(size: view.bounds.size, dark: dark, to: url) { context, _ in
            appearance.performAsCurrentDrawingAppearance {
                let rect = CGRect(origin: .zero, size: view.bounds.size)
                context.addPath(CGPath(roundedRect: rect, cornerWidth: 12, cornerHeight: 12, transform: nil))
                context.clip()
                context.setFillColor(NSColor.windowBackgroundColor.cgColor)
                context.fill(rect)
                view.displayIgnoringOpacity(view.bounds, in: NSGraphicsContext(cgContext: context, flipped: false))
            }
        }
    }

    static func predictionScreenshots(dictionary: URL, output: URL) throws {
        var settings = Settings()
        settings.predictAfterCommit = true
        let engine = try Engine(settings: settings)
        try engine.attachDictionaries(at: dictionary)
        let prediction = try commitWomen(engine.makeSession())
        guard prediction.isPredicting, !prediction.candidates.isEmpty else {
            throw Failure("上屏「我们」后没有可截图的联想候选")
        }
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        for dark in [false, true] {
            let appearance = dark ? "dark" : "light"
            try capture(prediction, size: .medium, dark: dark,
                        to: output.appendingPathComponent("prediction-\(appearance).png"))
        }
        print("已生成 2 张 M05 联想窗 PNG")
    }

    private static func longCandidate() throws -> Composition {
        let raw = try Engine().makeSession()
        let keys = String(repeating: "ABCDEFGHIJKLMNOPQRSTUVWXYZ", count: 4) + "ABCDEFGHIJKLMNOPQRSTUVWX"
        let long = try replay(keys, session: raw)
        let layout = CandidateRenderer.layout(long, size: .extraLarge, maxWidth: 1120)
        guard let cell = layout.cells.first, cell.textScale < 1,
              CTLineGetStringRange(cell.text).length == keys.utf16.count,
              try raw.key(Key(character: "1")).commit == keys else { throw Failure("超长候选未完整保留") }
        return long
    }

    /// Japanese is on by default, so previews show the fixed two-line
    /// composition unless a caller turns notes off.
    private static func capture(_ composition: Composition, size: CandidateSize, dark: Bool,
                                maxWidth: CGFloat = 1120, notesPossible: Bool = true, incognito: Bool = false,
                                memoryWarning: Bool = false, to url: URL) throws {
        let layout = CandidateRenderer.layout(composition, size: size, maxWidth: maxWidth, notesPossible: notesPossible,
                                              incognito: incognito, memoryWarning: memoryWarning)
        try capture(composition, layout: layout, dark: dark, to: url)
    }

    private static func capture(_ composition: Composition, layout: CandidateLayout, dark: Bool, to url: URL) throws {
        try capture(size: layout.size, dark: dark, to: url) { context, palette in
            CandidateRenderer.draw(composition, layout: layout, width: layout.size.width,
                                   palette: palette, hover: nil, in: context)
        }
    }

    private static func capture(size: CGSize, dark: Bool, to url: URL,
                                draw: (CGContext, CandidatePalette) -> Void) throws {
        let scale: CGFloat = 2
        let margin: CGFloat = 10
        guard let context = CGContext(
            data: nil, width: Int(ceil((size.width + 2 * margin) * scale)),
            height: Int(ceil((size.height + 2 * margin) * scale)),
            bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { throw Failure("无法创建截图位图") }
        context.scaleBy(x: scale, y: scale)
        context.translateBy(x: margin, y: margin)
        context.setShadow(offset: CGSize(width: 0, height: -2), blur: 5,
                          color: CandidatePalette.color(0, 0, 0, dark ? 0.42 : 0.20))
        context.beginTransparencyLayer(auxiliaryInfo: nil)
        draw(context, CandidatePalette(dark: dark))
        context.endTransparencyLayer()
        guard let image = context.makeImage(),
              let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
        else { throw Failure("无法编码截图") }
        CGImageDestinationAddImage(destination, image, nil)
        guard CGImageDestinationFinalize(destination) else { throw Failure("无法保存截图") }
    }
}
