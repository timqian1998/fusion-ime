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

FusionIMEApp.main()

private struct FusionIMEApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        WindowGroup { ContainerView(dictionary: dictionary) }
    }
}

final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication,
                     didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        if let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String {
            try? AppGroupProbe.writeAppMarker(in: AppGroupProbe.container, version: version)
        }
        return true
    }
}

private enum ContainerTab: String {
    case start, trial, guide, settings
}

struct ContainerView: View {
    let dictionary: URL
    private let preferences = AppPreferences(container: AppGroupProbe.container)
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @SceneStorage("container.selectedTab") private var selectedTab = ContainerTab.start
    @State private var settings = AppPreferences.defaults
    @State private var keyHaptics = false
    @State private var confirmingClear = false
    @State private var notice: String?

    private var scheme: TrialGuide.Scheme { TrialGuide.Scheme(rawValue: settings.scheme) ?? .quanpin }

    var body: some View {
        TabView(selection: $selectedTab) {
            NavigationStack { StartPage(selection: $selectedTab) }
                .tabItem { Label("开始", systemImage: "keyboard") }
                .tag(ContainerTab.start)
            NavigationStack { TrialPage(scheme: scheme) }
                .tabItem { Label("试打", systemImage: "character.cursor.ibeam") }
                .tag(ContainerTab.trial)
            NavigationStack { UsageGuidePage(scheme: scheme) }
                .tabItem { Label("指南", systemImage: "book") }
                .tag(ContainerTab.guide)
            NavigationStack { settingsPage }
                .tabItem { Label("设置", systemImage: "gearshape") }
                .tag(ContainerTab.settings)
        }
        .onAppear {
            do { settings = try preferences.load() }
            catch { notice = "暂时无法读取键盘设置。" }
            keyHaptics = (try? preferences.loadKeyHaptics()) ?? false
        }
        .alert(notice ?? "", isPresented: Binding(get: { notice != nil }, set: { if !$0 { notice = nil } })) {
            Button("好", role: .cancel) { notice = nil }
        }
    }

    private var settingsPage: some View {
        Form {
            inputSettings
            candidateSettings
            privacySettings
            Section {
                NavigationLink("关于") { about }
            }
        }
        .formStyle(.grouped)
        .containerPage("设置")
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
            Toggle("按键振动", isOn: Binding(get: { keyHaptics }, set: { enabled in
                do {
                    try preferences.saveKeyHaptics(enabled)
                    keyHaptics = enabled
                } catch {
                    notice = "无法保存键盘设置。"
                }
            }))
            NavigationLink {
                FuzzySettingsView(enabled: $settings.fuzzy) { enabled, pairs in
                    updateSettings { FuzzySettings.setEnabled(enabled, pairs: pairs, in: &$0) }
                }
                .readableContainer()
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
            Text("无痕模式开启时不会记录新的学习。键盘会在下次弹出时读取设置和清除请求。\n" + UsageGuide.fullAccess)
        }
    }

    private var about: some View {
        List {
            Section {
                Text(dictionaryStatus)
                Text("App 版本 \(Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0.0")")
                Text("引擎版本 \(Engine.version)")
                Text("融合输入法采用 GPL-3.0-only 许可证。随包词典使用各数据源的许可证。")
                    .foregroundStyle(.secondary)
                NavigationLink("词典来源和许可证") { LicenseNoticeView() }
            }
        }
        .listStyle(.insetGrouped)
        .containerPage("关于", detail: true)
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

private struct StartPage: View {
    @Binding var selection: ContainerTab

    var body: some View {
        List {
            Section {
                Text(UsageGuide.introduction)
            }
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Label("添加键盘", systemImage: "1.circle.fill")
                        .font(.headline)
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
            }
            Section {
                VStack(alignment: .leading, spacing: 8) {
                    Label("切换键盘", systemImage: "2.circle.fill")
                        .font(.headline)
                    Text("点按地球键切换，或按住地球键并选择「融合输入法」。")
                }
            }
            Section {
                tabButton("去试打", to: .trial)
                tabButton("看使用指南", to: .guide)
            }
        }
        .listStyle(.insetGrouped)
        .containerPage("融合输入法")
    }

    private func tabButton(_ title: String, to tab: ContainerTab) -> some View {
        Button {
            selection = tab
        } label: {
            HStack {
                Text(title)
                Spacer()
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
    }
}

private struct TrialPage: View {
    let scheme: TrialGuide.Scheme
    @State private var sample = ""
    @State private var selectedCard: TrialGuide.Card?
    @State private var focusRequest = 0

    var body: some View {
        ScrollViewReader { scroll in
            List {
                Section {
                    VStack(alignment: .leading, spacing: 12) {
                        if let selectedCard {
                            cardInstructions(selectedCard)
                                .font(.subheadline)
                                .foregroundStyle(.secondary)
                        }
                        editor
                    }
                    .id("trial-editor")
                }
                cardSection("中文", cards: TrialGuide.chineseCards(for: scheme), scroll: scroll)
                cardSection("日语罗马字", cards: TrialGuide.japaneseCards, scroll: scroll)
                cardSection("英文", cards: TrialGuide.englishCards, scroll: scroll)
                Section {
                    Text(scheme.schemeNote)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .listRowBackground(Color.clear)
                }
            }
            .listStyle(.insetGrouped)
            .scrollDismissesKeyboard(.interactively)
        }
        .containerPage("试打")
        .toolbar {
            if !sample.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("清空") { sample = "" }
                }
            }
        }
        .onDisappear {
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        }
        .onChange(of: scheme) { selectedCard = nil }
    }

    private var editor: some View {
        let placeholder = "点这里，再用地球键切到融合输入法"
        return ZStack(alignment: .topLeading) {
            TrialTextView(text: $sample, focusRequest: focusRequest, hint: placeholder)
                .frame(minHeight: 260)
            if sample.isEmpty {
                Text(placeholder)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 5)
                    .padding(.top, 8)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
        }
    }

    private func cardSection(_ title: String, cards: [TrialGuide.Card], scroll: ScrollViewProxy) -> some View {
        Section(title) {
            ForEach(cards) { card in
                Button {
                    sample = ""
                    selectedCard = card
                    scroll.scrollTo("trial-editor", anchor: .top)
                    focusRequest += 1
                } label: {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(alignment: .firstTextBaseline) {
                            Text(card.title).font(.headline)
                            Spacer(minLength: 8)
                            Image(systemName: "play.circle").foregroundStyle(.tint).accessibilityHidden(true)
                        }
                        cardInstructions(card)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .padding(14)
                    .background(Color(uiColor: .secondarySystemGroupedBackground),
                                in: RoundedRectangle(cornerRadius: 14))
                    .contentShape(RoundedRectangle(cornerRadius: 14))
                }
                .buttonStyle(.plain)
                .listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
            }
        }
    }

    private func cardInstructions(_ card: TrialGuide.Card) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(card.preparation).foregroundStyle(.secondary)
            ForEach(Array(card.steps.enumerated()), id: \.offset) { index, step in
                let number = card.steps.count > 1 ? "\(index + 1). " : ""
                let keys = Text(step.keys).monospaced().bold()
                Text("\(number)输入 \(keys) → \(step.result)")
            }
            Text(card.selection.instruction).foregroundStyle(.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// The trial field. A plain `UITextView` instead of SwiftUI's `TextEditor`: whenever the page
/// re-renders while the keyboard is composing (marked text), `TextEditor` writes its stale binding
/// back into the view, which drops the composition: the first letters land as plain text and the
/// keyboard starts over. This view never replaces the text while there is marked text.
private struct TrialTextView: UIViewRepresentable {
    @Binding var text: String
    let focusRequest: Int
    let hint: String

    func makeCoordinator() -> Coordinator { Coordinator(text: $text, focusRequest: focusRequest) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.textColor = .label
        view.backgroundColor = .clear
        view.textContainerInset = UIEdgeInsets(top: 8, left: 0, bottom: 8, right: 0)
        view.accessibilityLabel = "试打输入框"
        view.accessibilityHint = hint
        view.delegate = context.coordinator
        view.text = text
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        context.coordinator.text = $text
        if view.text != text, view.markedTextRange == nil || text.isEmpty {
            view.text = text
        }
        if focusRequest != context.coordinator.focusRequest {
            context.coordinator.focusRequest = focusRequest
            DispatchQueue.main.async { view.becomeFirstResponder() }
        }
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var text: Binding<String>
        var focusRequest: Int

        init(text: Binding<String>, focusRequest: Int) {
            self.text = text
            self.focusRequest = focusRequest
        }

        func textViewDidChange(_ view: UITextView) {
            if text.wrappedValue != view.text { text.wrappedValue = view.text }
        }
    }
}

private struct UsageGuidePage: View {
    let scheme: TrialGuide.Scheme

    var body: some View {
        List {
            Section { Text(UsageGuide.introduction) }
            Section { links([.typing, .candidates, .english]) }
            Section { links([.schemes, .punctuation, .japanese, .partial]) }
            Section { links([.privacy]) }
        }
        .listStyle(.insetGrouped)
        .containerPage("使用指南")
        .navigationDestination(for: UsageGuide.Topic.self) { topic in
            List(topic.items(for: scheme)) { item in
                VStack(alignment: .leading, spacing: 6) {
                    Text(item.action).font(.headline)
                    Text(item.effect)
                    ForEach(item.examples, id: \.keys) { example in
                        let keys = Text(example.keys).monospaced().bold()
                        Text("\(keys) → \(example.result)")
                            .foregroundStyle(.secondary)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, 4)
            }
            .listStyle(.insetGrouped)
            .containerPage(topic.title, detail: true)
        }
    }

    private func links(_ topics: [UsageGuide.Topic]) -> some View {
        ForEach(topics) { topic in
            NavigationLink(value: topic) {
                Label(topic.title, systemImage: topic.symbol)
            }
        }
    }
}

private struct ContainerTitleMode: ViewModifier {
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    func body(content: Content) -> some View {
        content.navigationBarTitleDisplayMode(dynamicTypeSize.isAccessibilitySize ? .inline : .large)
    }
}

private extension View {
    func containerPage(_ title: String, detail: Bool = false) -> some View {
        let page = readableContainer().navigationTitle(title)
        return Group {
            if detail { page.navigationBarTitleDisplayMode(.inline) }
            else { page.modifier(ContainerTitleMode()) }
        }
    }

    func readableContainer() -> some View {
        self.frame(maxWidth: 680)
            .frame(maxWidth: .infinity)
            .background(Color(uiColor: .systemGroupedBackground).ignoresSafeArea())
    }
}

/// The full third-party notices bundled with the app (generated from the shipped dictionaries
/// for archives), so every data source's licence and attribution is readable in the app.
struct LicenseNoticeView: View {
    var body: some View {
        NoticeText(text: Self.text)
            .containerPage("词典来源和许可证", detail: true)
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
