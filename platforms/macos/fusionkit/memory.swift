import CFusionIME

public struct MemoryIssue {
    public let code: UInt32
    public let line: UInt32
    public let message: String

    init?(_ issue: fusion_ime_memory_issue) {
        guard issue.code != FUSION_IME_MEMORY_NONE else { return nil }
        code = issue.code
        line = issue.line
        let bytes = UnsafeBufferPointer(start: issue.message.data, count: issue.message.len)
        message = String(decoding: bytes, as: UTF8.self)
    }

    public var reason: String {
        switch code {
        case UInt32(FUSION_IME_MEMORY_NOT_FOUND): return "文件或目录不存在"
        case UInt32(FUSION_IME_MEMORY_PERMISSION_DENIED): return "没有访问权限或文件为只读"
        case UInt32(FUSION_IME_MEMORY_INVALID_HEADER): return "词库文件的表头或版本不受支持"
        case UInt32(FUSION_IME_MEMORY_INVALID_ROW): return "词库记录格式不正确"
        case UInt32(FUSION_IME_MEMORY_LIMIT_EXCEEDED): return "超出词库大小或条数上限"
        case UInt32(FUSION_IME_MEMORY_INCOGNITO): return "无痕模式下无法执行此操作"
        case UInt32(FUSION_IME_MEMORY_INVALID_PATH): return "文件路径无效或为词库保留路径"
        case UInt32(FUSION_IME_MEMORY_LOCK_TIMEOUT): return "等待词库文件锁超时"
        case UInt32(FUSION_IME_MEMORY_STORAGE_FULL): return "磁盘空间或配额不足"
        case UInt32(FUSION_IME_MEMORY_FILE_BUSY): return "文件正被占用"
        case UInt32(FUSION_IME_MEMORY_INVALID_JOURNAL): return "学习记录文件损坏或格式无效"
        default: return "文件读写失败"
        }
    }

    public var localizedText: String { line == 0 ? reason : "第 \(line) 行，\(reason)" }
}

public struct MemoryImportReport {
    public let added: UInt32
    public let merged: UInt32
    public let skipped: UInt32
    public let firstIssue: MemoryIssue?
    public let error: MemoryIssue?
}

public struct MemoryExportReport {
    public let written: UInt32
    public let error: MemoryIssue?
}

public struct MemoryStatus {
    public let entries: UInt64
    public let unixMilliseconds: UInt64
    public let lastError: MemoryIssue?
    public let consecutiveFailures: UInt32
    public let fileAttached: Bool
    public let incognito: Bool
}
