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

        public var examples: [Example] {
            switch self {
            case .quanpin:
                return [
                    Example("整句", [Input("nihaoshijie", "你好世界")]),
                    Example("简拼", [Input("bj", "北京")]),
                    Example("全拼词组", [Input("xiaoku", "笑哭")]),
                    Example("中英混打", [Input("nihao", "你好"), Input("computer", "computer")]),
                ]
            case .xiaohe:
                return [
                    Example("词组", [Input("xnku", "笑哭")]),
                    Example("整句", [Input("nihcuijp", "你好世界")]),
                ]
            case .weiruan:
                return [
                    Example("词组", [Input("xcku", "笑哭")]),
                    Example("整句", [Input("nihkuijx", "你好世界")]),
                    Example("分号键", [Input("m;tm", "明天")]),
                ]
            }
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

    public struct Input {
        public let keys: String
        public let result: String

        fileprivate init(_ keys: String, _ result: String) {
            self.keys = keys
            self.result = result
        }
    }

    public static let japaneseFilterExample = Input("tsunami", "津波")
    public static let japanese = [japaneseFilterExample, Input("arubaito", "アルバイト")]
    public static let english = Input("computer", "computer")
    public static let directEnglish = Input("hello", "hello")
    public static let commaCycle = ["，", "、", ","]
    public static let longPressPunctuation = "。"
    public static let filters = ["全", "中", "日", "英"]
}
