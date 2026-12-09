public enum Language: UInt32 {
    case auto = 0, chinese, english, japanese, other

    public var forcedTitle: String {
        switch self {
        case .chinese: return "只看中文"
        case .japanese: return "只看日语"
        case .english: return "只看英文"
        default: return ""
        }
    }
}

public struct Candidate: Equatable {
    public let text: String
    public let reading: String
    public let annotation: String
    public let language: Language
    public let needsKanaNote: Bool
    public let coveredKeys: Int
    public let note: String
    let predicted: Bool
}

public struct CandidatePage: Equatable {
    public let index: Int
    public let hasPrevious: Bool
    public let hasNext: Bool

    public var label: String? {
        hasPrevious || hasNext ? String(index + 1) : nil
    }
}

public struct Composition: Equatable {
    public let handled: Bool
    public let commit: String
    public let selected: String
    public let remaining: String
    public let candidates: [Candidate]
    public let page: CandidatePage
    public let forcedLanguage: Language
    public let punctuation: PunctuationMode
    public let isPredicting: Bool
    public let isCompositionFull: Bool

    public var isActive: Bool { !selected.isEmpty || !remaining.isEmpty }

    public var displayReading: String {
        // The ABI includes the reading and the key coverage for candidates.
        // Use a Chinese reading only if it describes the entire remaining span.
        guard (forcedLanguage == .auto ? candidates.first?.language : forcedLanguage) == .chinese,
              let candidate = candidates.first(where: {
                  $0.language == .chinese && !$0.predicted &&
                      $0.coveredKeys == remaining.utf8.count && !$0.reading.isEmpty
              })
        else { return selected + remaining }
        return selected + candidate.reading
    }
}
