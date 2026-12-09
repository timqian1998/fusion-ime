import FusionKit
import SwiftUI

public enum FuzzySettings {
    public struct Section {
        let title: String
        let pairs: [String]

        func allEnabled(in enabled: [String]) -> Bool {
            pairs.allSatisfy(enabled.contains)
        }

        func actionTitle(in enabled: [String]) -> String {
            allEnabled(in: enabled) ? "全关" : "全开"
        }
    }

    static let sections = [
        Section(title: "声母", pairs: ["z-zh", "c-ch", "s-sh", "n-l", "h-f", "r-l"]),
        Section(title: "韵母", pairs: ["an-ang", "en-eng", "in-ing", "ian-iang", "uan-uang"]),
        Section(title: "hu 与 f 互通", pairs: ["fa-hua", "fan-huan", "fang-huang", "fei-hui", "fen-hun",
                                             "feng-hong", "fo-huo", "fu-hu"]),
    ]

    public static func summary(_ enabled: [String]) -> String {
        enabled.isEmpty ? "关" : "已开 \(enabled.count) 项"
    }

    public static func setEnabled(_ enabled: Bool, pairs: [String], in settings: inout FusionKit.Settings) {
        var selected = Set(settings.fuzzy)
        if enabled { selected.formUnion(pairs) }
        else { selected.subtract(pairs) }
        settings.fuzzy = FusionKit.Settings.fuzzyGroups.filter(selected.contains)
    }
}

public struct FuzzySettingsView: View {
    @Binding private var enabled: [String]
    private let update: (Bool, [String]) -> Void

    public init(enabled: Binding<[String]>, update: @escaping (Bool, [String]) -> Void) {
        _enabled = enabled
        self.update = update
    }

    public var body: some View {
        Form {
            ForEach(FuzzySettings.sections, id: \.title) { section in
                Section {
                    ForEach(section.pairs, id: \.self) { pair in
                        Toggle(pair.replacingOccurrences(of: "-", with: " = "), isOn: Binding(
                            get: { enabled.contains(pair) },
                            set: { update($0, [pair]) }
                        ))
                        .toggleStyle(.switch)
                    }
                } header: {
                    HStack {
                        Text(section.title)
                        Spacer()
                        let action = section.actionTitle(in: enabled)
                        Button(action) { update(!section.allEnabled(in: enabled), section.pairs) }
                            .buttonStyle(.borderless)
                            .foregroundStyle(.tint)
                            .accessibilityLabel("\(section.title)，\(action)")
                    }
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("模糊音")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
    }
}
