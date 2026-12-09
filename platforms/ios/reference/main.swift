import Foundation
import KeyboardKit

do {
    let arguments = CommandLine.arguments
    if arguments.count == 3, arguments[1] == "--typing-timing" {
        try KeyboardDiagnostics.typingTiming(dictionary: URL(fileURLWithPath: arguments[2], isDirectory: true))
        exit(0)
    }
    guard arguments.count == 2 || arguments.count == 3 else {
        throw KeyboardDiagnostics.Failure("usage: m14-reference DICTIONARY [SCREENSHOT_DIRECTORY] | --typing-timing DICTIONARY")
    }
    let dictionary = URL(fileURLWithPath: arguments[1], isDirectory: true)
    try KeyboardDiagnostics.run(dictionary: dictionary)
    if arguments.count == 3 {
        try MainActor.assumeIsolated {
            try KeyboardDiagnostics.screenshots(dictionary: dictionary,
                                                destination: URL(fileURLWithPath: arguments[2], isDirectory: true))
        }
    }
} catch {
    FileHandle.standardError.write(Data("M14 self-test FAIL: \(error)\n".utf8))
    exit(1)
}
