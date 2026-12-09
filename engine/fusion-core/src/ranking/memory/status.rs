use std::io::{self, ErrorKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum MemoryErrorCode {
    NotFound = 1,
    PermissionDenied = 2,
    InvalidHeader = 3,
    InvalidRow = 4,
    LimitExceeded = 5,
    Incognito = 6,
    InvalidPath = 7,
    LockTimeout = 8,
    StorageFull = 9,
    FileBusy = 10,
    InvalidJournal = 11,
    Io = 12,
}

impl MemoryErrorCode {
    pub const fn message(self) -> &'static str {
        match self {
            Self::NotFound => "File or parent directory does not exist.",
            Self::PermissionDenied => "Permission denied or file is read-only.",
            Self::InvalidHeader => "Unsupported memory TSV header.",
            Self::InvalidRow => "Invalid memory TSV record.",
            Self::LimitExceeded => "Memory file exceeds the supported limit.",
            Self::Incognito => "This operation is disabled in incognito mode.",
            Self::InvalidPath => "Invalid or reserved file path.",
            Self::LockTimeout => "Timed out waiting for the memory file lock.",
            Self::StorageFull => "Insufficient disk space or storage quota.",
            Self::FileBusy => "The memory file is in use.",
            Self::InvalidJournal => "The memory journal is invalid or damaged.",
            Self::Io => "An input/output error occurred.",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryIssue {
    pub code: MemoryErrorCode,
    pub message: &'static str,
    /// One-based physical TSV line, or zero when the error has no line.
    pub line: u32,
}

impl MemoryIssue {
    pub(super) fn new(code: MemoryErrorCode, line: u32) -> Self {
        Self {
            code,
            message: code.message(),
            line,
        }
    }

    pub(super) fn from_io(error: &io::Error) -> Self {
        use MemoryErrorCode as Code;
        let code = match error.kind() {
            ErrorKind::NotFound => Code::NotFound,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Code::PermissionDenied,
            ErrorKind::TimedOut => Code::LockTimeout,
            ErrorKind::ResourceBusy | ErrorKind::WouldBlock => Code::FileBusy,
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Code::StorageFull,
            ErrorKind::InvalidData | ErrorKind::UnexpectedEof => Code::InvalidJournal,
            ErrorKind::FileTooLarge => Code::LimitExceeded,
            ErrorKind::InvalidInput | ErrorKind::IsADirectory | ErrorKind::NotADirectory => {
                Code::InvalidPath
            }
            _ => Code::Io,
        };
        Self::new(code, 0)
    }

    pub(super) fn into_io(self) -> io::Error {
        use MemoryErrorCode as Code;
        let kind = match self.code {
            Code::NotFound => ErrorKind::NotFound,
            Code::PermissionDenied | Code::Incognito => ErrorKind::PermissionDenied,
            Code::InvalidHeader | Code::InvalidRow | Code::InvalidJournal => ErrorKind::InvalidData,
            Code::LimitExceeded => ErrorKind::FileTooLarge,
            Code::InvalidPath => ErrorKind::InvalidInput,
            Code::LockTimeout => ErrorKind::TimedOut,
            Code::StorageFull => ErrorKind::StorageFull,
            Code::FileBusy => ErrorKind::ResourceBusy,
            Code::Io => ErrorKind::Other,
        };
        io::Error::new(kind, self.message)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryImportReport {
    pub added: u32,
    pub merged: u32,
    pub skipped: u32,
    pub first_issue: Option<MemoryIssue>,
    pub error: Option<MemoryIssue>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryExportReport {
    pub written: u32,
    pub error: Option<MemoryIssue>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryFailure {
    pub issue: MemoryIssue,
    pub unix_milliseconds: u64,
    pub consecutive_failures: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MemoryStatus {
    pub file_attached: bool,
    pub incognito: bool,
    pub entries: usize,
    pub last_error: Option<MemoryFailure>,
}
