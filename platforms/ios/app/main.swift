import SwiftUI
import UIKit
import FusionKit
import KeyboardKit

private let dictionary = Bundle.main.bundleURL
    .appendingPathComponent("PlugIns/FusionKeyboard.appex/dict", isDirectory: true)

if CommandLine.arguments.contains("--self-test") {
    do {
        try KeyboardDiagnostics.run(dictionary: dictionary)
        exit(EXIT_SUCCESS)
    } catch {
        FileHandle.standardError.write(Data("M14 self-test FAIL: \(error)\n".utf8))
        exit(EXIT_FAILURE)
    }
}

UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(AppDelegate.self))

final class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?

    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        if let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String {
            try? AppGroupProbe.writeAppMarker(in: AppGroupProbe.container, version: version)
        }
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = UIHostingController(rootView: ContainerView(dictionary: dictionary))
        window.makeKeyAndVisible()
        self.window = window
        return true
    }
}

struct ContainerView: View {
    let dictionary: URL
    private let preferences = AppPreferences(container: AppGroupProbe.container)
    @State private var settings = AppPreferences.defaults
    @State private var sample = ""
    @State private var confirmingClear = false
    @State private var notice: String?

    var body: some View {
        NavigationStack {
            Form {
                Section("启用键盘") {
                    Text("设置 → 通用 → 键盘 → 键盘 → 添加新键盘 → 融合输入法")
                    Text("键盘可离线使用。若键盘读不到共享设置，它仍会用本机设置或默认值。")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                Section("输入") {
                    Picker("拼音方案", selection: setting(\.scheme)) {
                        Text("全拼").tag("quanpin")
                        Text("小鹤").tag("xiaohe")
                        Text("微软").tag("weiruan")
                    }
                    Picker("标点", selection: setting(\.punctuation)) {
                        ForEach(PunctuationMode.allCases, id: \.self) { Text($0.title).tag($0) }
                    }
                    Toggle("自动纠错", isOn: setting(\.autocorrect))
                    NavigationLink {
                        FuzzySettingsView(enabled: $settings.fuzzy) { enabled, pairs in
                            updateSettings { FuzzySettings.setEnabled(enabled, pairs: pairs, in: &$0) }
                        }
                    } label: {
                        LabeledContent("模糊音", value: FuzzySettings.summary(settings.fuzzy))
                    }
                }
                Section("候选") {
                    Toggle("日语候选", isOn: setting(\.japanese))
                    Toggle("英文候选", isOn: setting(\.english))
                    Toggle("上屏后联想", isOn: setting(\.predictAfterCommit))
                }
                Section {
                    Toggle("无痕模式", isOn: setting(\.incognito))
                    Button("清除学习记录", role: .destructive) { confirmingClear = true }
                } header: {
                    Text("隐私")
                } footer: {
                    Text("设置和清除请求会在键盘下次弹出时读取。")
                }
                Section("试打") {
                    TextEditor(text: $sample)
                        .frame(minHeight: 100)
                        .accessibilityLabel("试打输入框")
                }
                Section("关于") {
                    Text(dictionaryStatus)
                    Text("版本 \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0.0") · 引擎 \(Engine.version)")
                    Text("融合输入法 · GPL-3.0-only。随包词典使用各数据源的许可证。")
                        .foregroundStyle(.secondary)
                    DisclosureGroup("词典来源和许可证") {
                        Text("中文词库来自 AOSP PinyinIME 等项目，使用 Apache 2.0 等许可。日语词库以 SudachiDict 为基础，读音使用 Unicode 数据。英文和日语词频使用 Tatoeba 语料，外来语使用 UniDic（BSD-3-Clause）及 WOLD（CC BY 4.0）。")
                            .font(.footnote)
                    }
                }
            }
            .navigationTitle("融合输入法")
            .scrollDismissesKeyboard(.interactively)
            .onAppear {
                do { settings = try preferences.load() }
                catch { notice = "无法读取共享设置。" }
            }
            .confirmationDialog("清除学习记录？", isPresented: $confirmingClear, titleVisibility: .visible) {
                Button("清除学习记录", role: .destructive) {
                    do {
                        try preferences.requestClear()
                        notice = "已提交清除请求，键盘下次弹出时处理。"
                    } catch {
                        notice = "无法写入清除请求。"
                    }
                }
            } message: {
                Text("将移除键盘已学到的词和选词记录。")
            }
        }
        .alert(notice ?? "", isPresented: Binding(get: { notice != nil }, set: { if !$0 { notice = nil } })) {
            Button("好", role: .cancel) { notice = nil }
        }
    }

    private func setting<Value>(_ keyPath: WritableKeyPath<Settings, Value>) -> Binding<Value> {
        Binding(get: { settings[keyPath: keyPath] }, set: { value in
            updateSettings { $0[keyPath: keyPath] = value }
        })
    }

    private func updateSettings(_ update: (inout Settings) -> Void) {
        do {
            var next = try preferences.load()
            update(&next)
            try preferences.save(next)
            settings = next
        } catch {
            notice = "无法保存共享设置。"
        }
    }

    private var dictionaryStatus: String {
        let count = (try? FileManager.default.contentsOfDirectory(atPath: dictionary.path))?
            .filter { $0.hasSuffix(".dict") }.count ?? 0
        let source = Bundle.main.infoDictionary?["FusionDictionarySource"] as? String == "full"
            ? "内置完整词典" : "内置测试词典"
        return count > 0 ? "\(source) · \(count) 个文件" : "内置词典不可用"
    }
}
