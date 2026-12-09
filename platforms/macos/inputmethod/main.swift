import AppKit
import FusionKit
import InputMethodKit

let arguments = Array(CommandLine.arguments.dropFirst())
if !arguments.isEmpty {
    do {
        switch arguments.first {
        case "--self-test" where arguments.count == 2 || (arguments.count == 3 && arguments.last == "--benchmark"):
            try Diagnostics.selfTest(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                     benchmark: arguments.count == 3)
        case "--self-test-bundled" where arguments.count == 1:
            try Diagnostics.bundledSelfTest()
        case "--screenshots" where arguments.count == 3:
            try Diagnostics.screenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                        output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--candidate-fix-screenshots" where arguments.count == 3:
            try Diagnostics.candidateFixScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                    output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--mode-hint-screenshots" where arguments.count == 2:
            try Diagnostics.modeHintScreenshots(output: URL(fileURLWithPath: arguments[1], isDirectory: true))
        case "--prediction-screenshots" where arguments.count == 3:
            try Diagnostics.predictionScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                  output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--memory-screenshots" where arguments.count == 3:
            try Diagnostics.memoryScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                              output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--memory-status-screenshots" where arguments.count == 3:
            try Diagnostics.memoryStatusScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                    output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--composition-limit-screenshots" where arguments.count == 3:
            try Diagnostics.compositionLimitScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                        output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--auxiliary-screenshots" where arguments.count == 3:
            try Diagnostics.auxiliaryScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                 output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--shape-code-screenshots" where arguments.count == 3:
            try Diagnostics.shapeCodeScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                 output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--settings-window-check" where arguments.count == 2:
            try Diagnostics.settingsWindowCheck(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true))
        case "--width-sequence-screenshots" where arguments.count == 3:
            try Diagnostics.widthSequenceScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                     output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--settings-screenshots" where arguments.count == 3:
            try Diagnostics.settingsScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                                output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        case "--website-screenshots" where arguments.count == 3:
            try Diagnostics.websiteScreenshots(dictionary: URL(fileURLWithPath: arguments[1], isDirectory: true),
                                               output: URL(fileURLWithPath: arguments[2], isDirectory: true))
        default:
            throw Diagnostics.Failure("用法：fusion-imk --self-test DICT [--benchmark]，或 --self-test-bundled，或 --screenshots / --candidate-fix-screenshots / --prediction-screenshots / --memory-screenshots / --memory-status-screenshots / --composition-limit-screenshots / --auxiliary-screenshots / --shape-code-screenshots / --settings-screenshots / --width-sequence-screenshots / --website-screenshots DICT OUTPUT，或 --mode-hint-screenshots OUTPUT，或 --settings-window-check DICT")
        }
        exit(EXIT_SUCCESS)
    } catch {
        FileHandle.standardError.write(Data("\(error)\n".utf8))
        exit(EXIT_FAILURE)
    }
}

do {
    let runtime = try InputMethodRuntime()
    InputMethodRuntime.shared = runtime
    let bundle = Bundle.main
    let application = NSApplication.shared
    // Use the explicit Objective-C name from Info.plist.
    _ = FusionInputController.self
    guard let name = bundle.object(forInfoDictionaryKey: "InputMethodConnectionName") as? String,
          let identifier = bundle.bundleIdentifier,
          let server = IMKServer(name: name, bundleIdentifier: identifier) else {
        throw Diagnostics.Failure("IMK server initialization failed")
    }
    let termination = runtime.observeTermination(of: application)
    defer { NotificationCenter.default.removeObserver(termination) }
    // The update scripts stop the installed process with SIGTERM.
    let terminateSignal = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
    signal(SIGTERM, SIG_IGN)
    terminateSignal.setEventHandler { application.terminate(nil) }
    terminateSignal.resume()
    withExtendedLifetime((server, terminateSignal)) { application.run() }
} catch {
    InputMethodRuntime.log(.serverStart)
    exit(EXIT_FAILURE)
}
