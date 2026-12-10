public enum TrialGuide {
    public enum Scheme: String, CaseIterable {
        case quanpin, xiaohe, weiruan

        public var title: String {
            switch self {
            case .quanpin: return "全拼"
            case .xiaohe: return "小鹤双拼"
            case .weiruan: return "微软双拼"
            }
        }

        public var keyHint: String {
            switch self {
            case .quanpin: return "按完整的拼音输入。需要输入 ü 时用 v 键。"
            case .xiaohe: return "每个音节打两键。zh、ch、sh 分别用 v、i、u，ing 在 k 键。"
            case .weiruan: return "ing 在分号键，键盘第二行会多一个 ; 键。"
            }
        }

        var hello: Input {
            switch self {
            case .quanpin: return Input("nihao", "你好")
            case .xiaohe: return Input("nihc", "你好")
            case .weiruan: return Input("nihk", "你好")
            }
        }

        public var examples: [Example] {
            let mixed = Example("中英混打", [hello, TrialGuide.english])
            switch self {
            case .quanpin:
                return [
                    Example("整句", [Input("nihaoshijie", "你好世界")]),
                    Example("简拼", [Input("bj", "北京")]),
                    Example("全拼词组", [Input("xiaoku", "笑哭")]),
                    mixed,
                ]
            case .xiaohe:
                return [
                    Example("词组", [Input("xnku", "笑哭")]),
                    Example("整句", [Input("nihcuijp", "你好世界")]),
                    mixed,
                ]
            case .weiruan:
                return [
                    Example("词组", [Input("xcku", "笑哭")]),
                    Example("整句", [Input("nihkuijx", "你好世界")]),
                    Example("分号键", [Input("m;tm", "明天")]),
                    mixed,
                ]
            }
        }

        public var schemeNote: String {
            "例子按「\(title)」写，可以在「设置」里换方案。"
        }
    }

    public struct Example {
        public let title: String
        public let steps: [Input]

        fileprivate init(_ title: String, _ steps: [Input]) {
            self.title = title
            self.steps = steps
        }
    }

    public struct Input: Equatable {
        public let keys: String
        public let result: String

        init(_ keys: String, _ result: String) {
            self.keys = keys
            self.result = result
        }
    }

    public struct Card: Identifiable {
        public var id: String { title }
        public let title: String
        public let preparation: String
        public let steps: [Input]
        public let selection: Selection

        public enum Selection {
            case candidate, tap, direct

            public var instruction: String {
                switch self {
                case .candidate: return "首选按空格，其他候选点选。"
                case .tap: return "点选对应的候选。"
                case .direct: return "直接上屏；再点「英」切回。"
                }
            }
        }
    }

    public static func chineseCards(for scheme: Scheme) -> [Card] {
        scheme.examples.map { example in
            let preparation = example.steps.count > 1
                ? "保持底行「中」，开启「英文候选」。选完第一步再输入第二步。"
                : "保持底行「中」。"
            return Card(title: example.title, preparation: preparation, steps: example.steps, selection: .candidate)
        }
    }

    public static var japaneseCards: [Card] {
        japanese.map { Card(title: $0.result, preparation: "保持底行「中」，开启「日语候选」。",
                            steps: [$0], selection: .tap) }
    }

    public static let englishCards = [
        Card(title: "英文候选", preparation: "保持底行「中」，开启「英文候选」。",
             steps: [english], selection: .tap),
        Card(title: "纯英文直输", preparation: "点底行的「中」，等它显示「英」。",
             steps: [directEnglish], selection: .direct),
    ]

    public static let japaneseFilterExample = Input("tsunami", "津波")
    public static let japanese = [japaneseFilterExample, Input("arubaito", "アルバイト")]
    public static let english = Input("computer", "computer")
    public static let directEnglish = Input("hello", "hello")
    public static let commaCycle = ["，", "、", ","]
    public static let longPressPunctuation = "。"
    public static let filters = ["全", "中", "日", "英"]
}
