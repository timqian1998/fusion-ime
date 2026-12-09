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
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @State private var settings = AppPreferences.defaults
    @State private var sample = ""
    @State private var confirmingClear = false
    @State private var notice: String?

    private var scheme: TrialGuide.Scheme { TrialGuide.Scheme(rawValue: settings.scheme) ?? .quanpin }

    var body: some View {
        NavigationStack {
            Form {
                gettingStarted
                Section {
                    NavigationLink {
                        TrialGuideView(scheme: scheme, sample: $sample)
                    } label: {
                        Label("试试这些", systemImage: "book")
                    }
                }
                Section("试打") {
                    TrialEditor(text: $sample)
                }
                inputSettings
                candidateSettings
                privacySettings
                about
            }
            .navigationTitle("融合输入法")
            .navigationBarTitleDisplayMode(dynamicTypeSize.isAccessibilitySize ? .inline : .large)
            .containerFormLayout()
            .onAppear {
                do { settings = try preferences.load() }
                catch { notice = "暂时无法读取键盘设置。" }
            }
        }
        .alert(notice ?? "", isPresented: Binding(get: { notice != nil }, set: { if !$0 { notice = nil } })) {
            Button("好", role: .cancel) { notice = nil }
        }
    }

    private var gettingStarted: some View {
        Section("开始使用") {
            VStack(alignment: .leading, spacing: 8) {
                Text("1. 添加键盘").font(.headline)
                Text("在本 App 的设置页点「键盘」，打开「融合输入法」。")
                Button {
                    if let url = URL(string: UIApplication.openSettingsURLString) {
                        UIApplication.shared.open(url)
                    }
                } label: {
                    Text("打开设置")
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                Text("也可以前往「设置 → 通用 → 键盘 → 键盘 → 添加新键盘 → 融合输入法」。")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("2. 切换键盘").font(.headline)
                Text("点按地球键切换，或按住地球键并选择「融合输入法」。")
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("3. 完全访问无需开启").font(.headline)
                Text("键盘离线运行。打字、学习和设置在关闭完全访问时也能使用。")
            }
        }
    }

    private var inputSettings: some View {
        Section {
            VStack(alignment: .leading, spacing: 6) {
                settingsPicker("拼音方案", selection: setting(\.scheme)) {
                    ForEach(TrialGuide.Scheme.allCases, id: \.self) { Text($0.title).tag($0.rawValue) }
                }
                Text(scheme.keyHint)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            settingsPicker("标点", selection: setting(\.punctuation)) {
                ForEach(PunctuationMode.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            Toggle("自动纠错", isOn: setting(\.autocorrect))
            NavigationLink {
                FuzzySettingsView(enabled: $settings.fuzzy) { enabled, pairs in
                    updateSettings { FuzzySettings.setEnabled(enabled, pairs: pairs, in: &$0) }
                }
                .containerFormLayout()
            } label: {
                let summary = FuzzySettings.summary(settings.fuzzy)
                if dynamicTypeSize.isAccessibilitySize {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("模糊音")
                        Text(summary).foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                } else {
                    LabeledContent("模糊音", value: summary)
                }
            }
        } header: {
            Text("输入")
        } footer: {
            Text("自动纠错会为常见拼写错误提供候选。模糊音可让容易混淆的读音互通，例如 z 和 zh。")
        }
    }

    private var candidateSettings: some View {
        Section {
            Toggle("日语候选", isOn: setting(\.japanese))
            Toggle("英文候选", isOn: setting(\.english))
            Toggle("上屏后联想", isOn: setting(\.predictAfterCommit))
        } header: {
            Text("候选")
        } footer: {
            Text("开启日语或英文候选后，输入日语罗马字或英文单词时会看到对应词。上屏后联想会在选词后推荐下一个词。")
        }
    }

    private var privacySettings: some View {
        Section {
            Toggle("无痕模式", isOn: setting(\.incognito))
            Button("清除学习记录", role: .destructive) { confirmingClear = true }
                .confirmationDialog("清除学习记录？", isPresented: $confirmingClear, titleVisibility: .visible) {
                    Button("清除学习记录", role: .destructive, action: requestClear)
                } message: {
                    Text("将移除键盘已学到的词和选词记录。")
                }
        } header: {
            Text("隐私")
        } footer: {
            Text("无痕模式开启时不会记录新的学习。键盘会在下次弹出时读取设置和清除请求。")
        }
    }

    private var about: some View {
        Section("关于") {
            Text(dictionaryStatus)
            Text("App 版本 \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0.0")")
            Text("引擎版本 \(Engine.version)")
            Text("融合输入法采用 GPL-3.0-only 许可证。随包词典使用各数据源的许可证。")
                .foregroundStyle(.secondary)
            NavigationLink("词典来源和许可证") { LicenseNoticeView() }
        }
    }

    private func settingsPicker<Value: Hashable, Options: View>(
        _ title: String, selection: Binding<Value>, @ViewBuilder options: () -> Options
    ) -> some View {
        let picker = Picker(title, selection: selection, content: options).pickerStyle(.menu)
        return Group {
            if dynamicTypeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 4) {
                    Text(title).accessibilityHidden(true)
                    picker.labelsHidden().accessibilityLabel(title)
                }
            } else {
                picker
            }
        }
    }

    private func requestClear() {
        do {
            try preferences.requestClear()
            notice = "已提交清除请求，键盘下次弹出时处理。"
        } catch {
            notice = "无法提交清除请求。"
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
            notice = "无法保存键盘设置。"
        }
    }

    private var dictionaryStatus: String {
        let files = try? FileManager.default.contentsOfDirectory(atPath: dictionary.path)
        guard files?.contains(where: { $0.hasSuffix(".dict") }) == true else { return "内置词典不可用" }
        return Bundle.main.infoDictionary?["FusionDictionarySource"] as? String == "full"
            ? "已内置中、日、英离线词典" : "此版本内置供试打的示例词典"
    }
}

private struct TrialGuideView: View {
    @State private var scheme: TrialGuide.Scheme
    @Binding private var sample: String

    init(scheme: TrialGuide.Scheme, sample: Binding<String>) {
        _scheme = State(initialValue: scheme)
        _sample = sample
    }

    var body: some View {
        Form {
            Section {
                TrialEditor(text: $sample)
            } header: {
                Text("试打")
            } footer: {
                Text("点输入框，再用地球键切到融合输入法。每组例子可以从空白处开始试打。")
            }
            Section {
                Picker("示例方案", selection: $scheme) {
                    ForEach(TrialGuide.Scheme.allCases, id: \.self) { Text($0.title).tag($0) }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .accessibilityLabel("示例方案")
                Text(scheme.keyHint)
                    .foregroundStyle(.secondary)
            } header: {
                Text("示例方案")
            } footer: {
                Text("这里仅切换示例。试打其他方案前，请在首页的「拼音方案」选择对应方案。")
            }
            Section {
                ForEach(scheme.examples, id: \.title) { example in
                    VStack(alignment: .leading, spacing: 8) {
                        Text(example.title).font(.headline)
                        ForEach(example.steps, id: \.keys) { step in
                            inputExample(step)
                        }
                        if example.steps.count > 1 {
                            Text("开启「英文候选」，先选第一个词，再继续输入第二个词。")
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            } header: {
                Text("中文")
            } footer: {
                Text("保留底行「中」状态。候选在首位时按空格上屏，在其他位置时点选。")
            }
            Section {
                ForEach(TrialGuide.japanese, id: \.keys) { inputExample($0) }
            } header: {
                Text("日语罗马字")
            } footer: {
                Text("开启「日语候选」后，三种拼音方案都照罗马字输入，再点对应的日语候选。")
            }
            Section {
                VStack(alignment: .leading, spacing: 6) {
                    Text("英文候选").font(.headline)
                    inputExample(TrialGuide.english)
                    Text("保持底行「中」并开启「英文候选」，点选拼写相同的英文词。")
                }
                VStack(alignment: .leading, spacing: 6) {
                    Text("纯英文直输").font(.headline)
                    Text("点底行的「中」，等它显示「英」后输入 \(TrialGuide.directEnglish.keys)。屏幕会直接出现 \(TrialGuide.directEnglish.result)。再点「英」切回。")
                }
            } header: {
                Text("英文")
            }
            Section("标点") {
                Text("在空白处或中文后快速连按逗号，刚输入的符号会依次换成\(TrialGuide.commaCycle.map { "「\($0)」" }.joined(separator: "、"))。")
                Text("长按逗号可看到更多标点，试着点选「\(TrialGuide.longPressPunctuation)」。")
            }
            Section("候选栏") {
                Text("组字时按空格选第一个候选。点候选栏右侧箭头可以展开列表，向下滚动找词。")
                Text("展开后可按右侧「\(TrialGuide.filters.joined(separator: " / "))」筛选，再点要输入的词。")
                let example = TrialGuide.japaneseFilterExample
                Text("试着输入 \(example.keys)，展开候选后选「日」，再点「\(example.result)」。")
            }
        }
        .navigationTitle("试试这些")
        .navigationBarTitleDisplayMode(.inline)
        .containerFormLayout()
    }

    private func inputExample(_ input: TrialGuide.Input) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("输入 \(Text(input.keys).monospaced().bold())")
            Text("候选 \(input.result)").foregroundStyle(.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .combine)
    }
}

private struct TrialEditor: View {
    @Binding var text: String

    var body: some View {
        TextEditor(text: $text)
            .font(.body)
            .frame(minHeight: 96)
            .accessibilityLabel("试打输入框")
    }
}

private extension View {
    func containerFormLayout() -> some View {
        self.formStyle(.grouped)
            .scrollDismissesKeyboard(.interactively)
            .frame(maxWidth: 680)
            .frame(maxWidth: .infinity)
            .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
    }
}

/// The full third-party notices bundled with the app (generated from the shipped dictionaries
/// for archives), so every data source's licence and attribution is readable in the app.
struct LicenseNoticeView: View {
    var body: some View {
        NoticeText(text: Self.text)
            .navigationTitle("词典来源和许可证")
            .navigationBarTitleDisplayMode(.inline)
    }

    static var text: String {
        let licenses = Bundle.main.bundleURL.appendingPathComponent("licenses", isDirectory: true)
        let summary = """
        中文词库主要来自 AOSP PinyinIME、jieba、THUOCL、pinyin-data，人名来自 Wikidata（CC0），\
        日语词库以 SudachiDict 为基础，英文和日语词频来自 Tatoeba，外来语来自 UniDic 和 WOLD。\
        各数据源的许可和署名见下文。


        """
        for name in ["THIRD_PARTY_NOTICES.md", "NOTICE.md"] {
            if let notice = try? String(contentsOf: licenses.appendingPathComponent(name), encoding: .utf8) {
                return summary + notice
            }
        }
        return summary
    }
}

private struct NoticeText: UIViewRepresentable {
    let text: String

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.isSelectable = true
        view.adjustsFontForContentSizeCategory = true
        view.font = .preferredFont(forTextStyle: .footnote)
        view.textColor = .label
        view.backgroundColor = .systemBackground
        view.textContainerInset = UIEdgeInsets(top: 16, left: 16, bottom: 16, right: 16)
        view.text = text
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {}
}
