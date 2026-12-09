import CFusionIME

public enum AuxiliarySource: Equatable {
    case off, radical, xiaohe, radicalFallback
}

public struct AuxiliaryImportReport: CustomStringConvertible {
    public enum Format: Equatable {
        case unknown, twoColumn, soundShape, rime

        fileprivate init(_ code: UInt32) {
            switch code {
            case UInt32(FUSION_IME_AUX_FORMAT_TWO_COLUMN): self = .twoColumn
            case UInt32(FUSION_IME_AUX_FORMAT_SOUND_SHAPE): self = .soundShape
            case UInt32(FUSION_IME_AUX_FORMAT_RIME): self = .rime
            default: self = .unknown
            }
        }

        fileprivate var title: String {
            switch self {
            case .unknown: return "未识别"
            case .twoColumn: return "两列形码表"
            case .soundShape: return "小鹤音形表"
            case .rime: return "Rime 码表"
            }
        }
    }

    public enum Failure: Equatable, CustomStringConvertible {
        case read, encoding, notXiaohe, write, unknown(UInt32)

        fileprivate init?(_ code: UInt32) {
            switch code {
            case UInt32(FUSION_IME_AUX_IMPORT_OK): return nil
            case UInt32(FUSION_IME_AUX_IMPORT_READ): self = .read
            case UInt32(FUSION_IME_AUX_IMPORT_ENCODING): self = .encoding
            case UInt32(FUSION_IME_AUX_IMPORT_NOT_XIAOHE): self = .notXiaohe
            case UInt32(FUSION_IME_AUX_IMPORT_WRITE): self = .write
            default: self = .unknown(code)
            }
        }

        public var description: String {
            switch self {
            // ABI 13 supplies the error category without the underlying I/O message.
            case .read: return "无法读取源文件"
            case .encoding: return "无法解码源文件，请使用 UTF-8、带 BOM 的 UTF-16，或 GB18030"
            case .notXiaohe: return "不像小鹤形码表：至少需要 2,000 个单字，音形表的读音吻合率至少为 90%"
            case .write: return "无法保存形码表"
            case .unknown(let code): return "未知导入错误（\(code)）"
            }
        }
    }

    public struct Issue: Equatable {
        public let line: Int
        public let summary: String
    }

    public let format: Format
    public let error: Failure?
    public let characters: Int
    public let ignored: Int
    public let malformed: Int
    public let multiCharacter: Int
    public let readingMismatch: Int
    public let phoneticRows: Int
    public let phoneticMatches: Int
    public let firstIssue: Issue?

    public var skipped: Int { ignored + malformed + multiCharacter + readingMismatch }

    init(_ report: fusion_ime_aux_import_report) {
        format = Format(report.format)
        error = Failure(report.error)
        characters = report.characters
        ignored = report.ignored
        malformed = report.malformed
        multiCharacter = report.multi_character
        readingMismatch = report.reading_mismatch
        phoneticRows = report.phonetic_rows
        phoneticMatches = report.phonetic_matches
        firstIssue = report.first_line == 0 ? nil : withUnsafeBytes(of: report.first_summary) { bytes in
            Issue(line: report.first_line, summary: String(decoding: bytes.prefix(report.first_summary_len), as: UTF8.self))
        }
    }

    public var description: String {
        var text = """
        格式：\(format.title)
        单字：\(characters)
        跳过：\(skipped) 行（空行、表头或注释 \(ignored)，格式错误 \(malformed)，多字 \(multiCharacter)，读音不符 \(readingMismatch)）
        """
        if phoneticRows > 0 { text += "\n小鹤双拼吻合：\(phoneticMatches)/\(phoneticRows)" }
        if let issue = firstIssue { text += "\n首处跳过的数据：第 \(issue.line) 行，\(issue.summary)" }
        return text
    }
}
