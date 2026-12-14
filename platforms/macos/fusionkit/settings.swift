import Foundation

public enum CandidateSize: String, CaseIterable, Codable {
    case small, medium, large
    case extraLarge = "extra_large"

    public var title: String {
        switch self {
        case .small: return "小"
        case .medium: return "中"
        case .large: return "大"
        case .extraLarge: return "特大"
        }
    }

    public var pointSize: CGFloat {
        switch self {
        case .small: return 12
        case .medium: return 18
        case .large: return 21
        case .extraLarge: return 24
        }
    }
}

public enum PunctuationMode: String, CaseIterable, Codable {
    case followLanguage = "follow_language"
    case alwaysFullwidth = "always_fullwidth"

    public var title: String {
        self == .followLanguage ? "跟着语言" : "总是全角"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let value = try container.decode(String.self)
        // T64 dropped "always_halfwidth" from the settings; such files follow
        // the language and get the new value on the next save.
        guard let mode = value == "always_halfwidth" ? .followLanguage : Self(rawValue: value) else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "unknown punctuation mode \(value)")
        }
        self = mode
    }
}

public enum ShiftToggle: String, CaseIterable, Codable {
    case both, left, right, off
}

public enum AuxiliaryScheme: String, Codable {
    case radical, xiaohe
}

public struct Settings: Equatable, Decodable {
    // Ordered by the corresponding FUSION_IME_FUZZY_* bits in the ABI.
    public static let fuzzyGroups = [
        "z-zh", "c-ch", "s-sh", "n-l", "h-f", "r-l", "an-ang", "en-eng", "in-ing",
        "ian-iang", "uan-uang", "fa-hua", "fan-huan", "fang-huang", "fei-hui",
        "fen-hun", "feng-hong", "fo-huo", "fu-hu",
    ]

    public var scheme = "quanpin"
    public var fuzzy: [String] = []
    public var auxiliary = false
    public var auxiliaryScheme = AuxiliaryScheme.radical
    public var showShapeCodes = false
    public var candidateSize = CandidateSize.medium
    // User 2026-12-13: 「标点这一项，还是改回默认跟随语言。」 (T78)
    public var punctuation = PunctuationMode.followLanguage
    public var japanese = true
    public var english = true
    public var autocorrect = true
    public var predictAfterCommit = false
    public var incognito = false
    public var englishMode = false
    public var shiftToggle = ShiftToggle.both
    public var punctuationRepeat = true
    public var punctuationRepeatMS: UInt64 = 600
    // User 2026-12-12: 「你把用什么翻页这个做一个选项出来」 (T76, M34). The same
    // fields as on Windows, all on, also for files without them.
    public var pagingArrows = true
    public var pagingMinusEqual = true
    public var pagingBrackets = true

    public init() {}

    var showsShapeCodes: Bool { auxiliary && showShapeCodes }

    /// M18b: candidate notes (kana readings, loanword originals, shape codes)
    /// can only appear with Japanese or shape codes on.
    public var candidateNotesPossible: Bool { japanese || showsShapeCodes }

    /// Written with every save. Saves write all fields, so a file does not say
    /// whether a value was chosen or was only the default of its day; this says
    /// which defaults it was written under. Version 1: punctuation follows the
    /// language.
    private static let defaultsVersion = 1

    private enum CodingKeys: String, CodingKey {
        case defaultsVersion = "defaults_version"
        case scheme, fuzzy, punctuation, japanese, english, autocorrect, incognito
        case auxiliary = "aux"
        case auxiliaryScheme = "aux_scheme"
        case showShapeCodes = "show_shape_codes"
        case predictAfterCommit = "predict_after_commit"
        case candidateSize = "candidate_size"
        case englishMode = "english_mode"
        case shiftToggle = "shift_toggle"
        case punctuationRepeat = "punctuation_repeat"
        case punctuationRepeatMS = "punctuation_repeat_ms"
        case pagingArrows = "paging_arrows"
        case pagingMinusEqual = "paging_minus_equal"
        case pagingBrackets = "paging_brackets"
    }

    public init(from decoder: Decoder) throws {
        let fields = try decoder.container(keyedBy: CodingKeys.self)
        scheme = try fields.decodeIfPresent(String.self, forKey: .scheme) ?? scheme
        let groups = try fields.decodeIfPresent([String].self, forKey: .fuzzy) ?? []
        guard groups.allSatisfy(Self.fuzzyGroups.contains) else { throw SettingsFile.Error.invalidFuzzyGroup }
        fuzzy = Self.fuzzyGroups.filter(groups.contains)
        auxiliary = try fields.decodeIfPresent(Bool.self, forKey: .auxiliary) ?? auxiliary
        auxiliaryScheme = try fields.decodeIfPresent(AuxiliaryScheme.self, forKey: .auxiliaryScheme) ?? auxiliaryScheme
        showShapeCodes = try fields.decodeIfPresent(Bool.self, forKey: .showShapeCodes) ?? showShapeCodes
        candidateSize = try fields.decodeIfPresent(CandidateSize.self, forKey: .candidateSize) ?? candidateSize
        let version = try fields.decodeIfPresent(Int.self, forKey: .defaultsVersion) ?? 0
        let savedPunctuation = try fields.decodeIfPresent(PunctuationMode.self, forKey: .punctuation)
        // Always fullwidth was the default from 2026-12-10 to version 1, so an
        // older file's value counts as that default and not as a choice. This
        // has to happen on reading: the iOS keyboard cannot write the file.
        if let savedPunctuation, version >= 1 || savedPunctuation != .alwaysFullwidth {
            punctuation = savedPunctuation
        }
        japanese = try fields.decodeIfPresent(Bool.self, forKey: .japanese) ?? japanese
        english = try fields.decodeIfPresent(Bool.self, forKey: .english) ?? english
        autocorrect = try fields.decodeIfPresent(Bool.self, forKey: .autocorrect) ?? autocorrect
        predictAfterCommit = try fields.decodeIfPresent(Bool.self, forKey: .predictAfterCommit) ?? predictAfterCommit
        incognito = try fields.decodeIfPresent(Bool.self, forKey: .incognito) ?? incognito
        englishMode = try fields.decodeIfPresent(Bool.self, forKey: .englishMode) ?? englishMode
        shiftToggle = try fields.decodeIfPresent(ShiftToggle.self, forKey: .shiftToggle) ?? shiftToggle
        punctuationRepeat = try fields.decodeIfPresent(Bool.self, forKey: .punctuationRepeat) ?? punctuationRepeat
        punctuationRepeatMS = try fields.decodeIfPresent(UInt64.self, forKey: .punctuationRepeatMS) ?? punctuationRepeatMS
        pagingArrows = try fields.decodeIfPresent(Bool.self, forKey: .pagingArrows) ?? pagingArrows
        pagingMinusEqual = try fields.decodeIfPresent(Bool.self, forKey: .pagingMinusEqual) ?? pagingMinusEqual
        pagingBrackets = try fields.decodeIfPresent(Bool.self, forKey: .pagingBrackets) ?? pagingBrackets
    }

    fileprivate func writeFields(to fields: inout [String: Any]) {
        fields[CodingKeys.defaultsVersion.rawValue] = Self.defaultsVersion
        fields[CodingKeys.scheme.rawValue] = scheme
        fields[CodingKeys.fuzzy.rawValue] = fuzzy
        fields[CodingKeys.auxiliary.rawValue] = auxiliary
        fields[CodingKeys.auxiliaryScheme.rawValue] = auxiliaryScheme.rawValue
        fields[CodingKeys.showShapeCodes.rawValue] = showShapeCodes
        fields[CodingKeys.candidateSize.rawValue] = candidateSize.rawValue
        fields[CodingKeys.punctuation.rawValue] = punctuation.rawValue
        fields[CodingKeys.japanese.rawValue] = japanese
        fields[CodingKeys.english.rawValue] = english
        fields[CodingKeys.autocorrect.rawValue] = autocorrect
        fields[CodingKeys.predictAfterCommit.rawValue] = predictAfterCommit
        fields[CodingKeys.incognito.rawValue] = incognito
        fields[CodingKeys.englishMode.rawValue] = englishMode
        fields[CodingKeys.shiftToggle.rawValue] = shiftToggle.rawValue
        fields[CodingKeys.punctuationRepeat.rawValue] = punctuationRepeat
        fields[CodingKeys.punctuationRepeatMS.rawValue] = punctuationRepeatMS
        fields[CodingKeys.pagingArrows.rawValue] = pagingArrows
        fields[CodingKeys.pagingMinusEqual.rawValue] = pagingMinusEqual
        fields[CodingKeys.pagingBrackets.rawValue] = pagingBrackets
    }
}

public struct SettingsFile {
    public enum Error: Swift.Error {
        case invalidObject, invalidFuzzyGroup
    }

    public let url: URL

    public init(url: URL) { self.url = url }

    private func contents() throws -> Data? {
        do {
            return try Data(contentsOf: url)
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
            return nil
        }
    }

    public func load() throws -> Settings {
        guard let data = try contents() else { return Settings() }
        return try JSONDecoder().decode(Settings.self, from: data)
    }

    public func save(_ settings: Settings) throws {
        var fields = try object()
        settings.writeFields(to: &fields)
        try write(fields)
    }

    /// A top-level field that `Settings` does not model, such as the macOS
    /// one-time 使用指南 hint (M27). `save` keeps such fields. Nil when the
    /// file or the field is missing.
    public func extraField(_ key: String) throws -> Any? { try object()[key] }

    /// Write one field that `Settings` does not model and keep the rest of
    /// the file. Creates the file when it is missing.
    public func setExtraField(_ key: String, _ value: Any) throws {
        var fields = try object()
        fields[key] = value
        try write(fields)
    }

    private func object() throws -> [String: Any] {
        guard let data = try contents() else { return [:] }
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw Error.invalidObject
        }
        return object
    }

    private func write(_ fields: [String: Any]) throws {
        var data = try JSONSerialization.data(withJSONObject: fields, options: [.prettyPrinted, .sortedKeys])
        data.append(0x0a)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url, options: .atomic)
    }
}

public struct Scheme: Decodable, Equatable {
    public let id: String
    public let name: String

    public static let fullPinyin = Scheme(id: "quanpin", name: "全拼")

    public static func catalog(at url: URL) throws -> [Scheme] {
        struct Catalog: Decodable { let schemes: [Scheme] }
        let catalog = try JSONDecoder().decode(Catalog.self, from: Data(contentsOf: url))
        let supported = catalog.schemes.filter { scheme in
            var settings = Settings()
            settings.scheme = scheme.id
            return (try? Engine(settings: settings)) != nil
        }
        let primary = ["xiaohe", "weiruan"].compactMap { id in supported.first { $0.id == id } }
        return [.fullPinyin] + primary + supported.filter { !primary.contains($0) }
    }
}
