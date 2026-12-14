public enum UsageGuide {
    public static let introduction = "直接打字就行：中文、日语、英文会自动识别，不用来回切换。"
    public static let fullAccess = "键盘离线运行，不需要开启完全访问。打字、学习和设置都不依赖它。"

    public enum Behavior: CaseIterable {
        case letters, space, select, enter, backspace, moveCursor
        case expand, filter, reading
        case english, shift, capsLock
        case quanpinKeys, xiaoheKeys, weiruanKeys, schemeExamples
        case punctuation, commaCycle, longPressComma, numbers
        case romaji, mandarinReading
        case partialSelection, undoPartial
        case learning, incognito, clearLearning, offline
    }

    public struct Item: Identifiable {
        public var id: Behavior { behavior }
        public let behavior: Behavior
        public let action: String
        public let effect: String
        public let examples: [TrialGuide.Input]

        fileprivate init(_ behavior: Behavior, _ action: String, _ effect: String,
                         examples: [TrialGuide.Input] = []) {
            self.behavior = behavior
            self.action = action
            self.effect = effect
            self.examples = examples
        }
    }

    public enum Topic: String, CaseIterable, Identifiable {
        case typing, candidates, english, schemes, punctuation, japanese, partial, privacy

        public var id: Self { self }

        public var title: String {
            switch self {
            case .typing: return "打字和选词"
            case .candidates: return "候选栏"
            case .english: return "中英切换"
            case .schemes: return "拼音方案"
            case .punctuation: return "标点"
            case .japanese: return "日语"
            case .partial: return "分步选字"
            case .privacy: return "学习和隐私"
            }
        }

        public var symbol: String {
            switch self {
            case .typing: return "keyboard"
            case .candidates: return "list.bullet"
            case .english: return "character.bubble"
            case .schemes: return "keyboard.badge.ellipsis"
            case .punctuation: return "number"
            case .japanese: return "character"
            case .partial: return "rectangle.split.2x1"
            case .privacy: return "hand.raised"
            }
        }

        public func items(for scheme: TrialGuide.Scheme) -> [Item] {
            switch self {
            case .typing:
                return [
                    Item(.letters, "输入拼音、日语罗马字或英文", "正在输入的字母会带下划线，键盘上方会出现候选。",
                         examples: [scheme.hello, TrialGuide.japaneseFilterExample, TrialGuide.english]),
                    Item(.space, "组字时按空格", "上屏第一个候选。"),
                    Item(.select, "点按候选", "选中的整词会上屏。"),
                    Item(.enter, "组字时按回车", "上屏原样的字母。"),
                    Item(.backspace, "组字时按删除键", "删掉最后一个输入键。"),
                    Item(.moveCursor, "按住空格左右滑动", "移动光标。"),
                ]
            case .candidates:
                return [
                    Item(.expand, "点候选栏右侧箭头", "展开候选，上下滚动找词。再点箭头收起。"),
                    Item(.filter, "组字时展开候选并筛选",
                         "点右侧「\(TrialGuide.filters.joined(separator: " / "))」，可以看全部候选或只看一种语言。试试点「日」，再点「\(TrialGuide.japaneseFilterExample.result)」。",
                         examples: [TrialGuide.japaneseFilterExample]),
                    Item(.reading, "展开候选找日语汉字词", "有读音的候选会标出假名。"),
                ]
            case .english:
                return [
                    Item(.english, "点底行的「中」", "切到纯英文直输，按字母就直接上屏。再点「英」切回。",
                         examples: [TrialGuide.directEnglish]),
                    Item(.shift, "单点 ⇧", "下一个字母变成大写。"),
                    Item(.capsLock, "快速双点 ⇧", "锁定大写。再点一次恢复小写。"),
                ]
            case .schemes:
                return [
                    Item(.quanpinKeys, TrialGuide.Scheme.quanpin.title, TrialGuide.Scheme.quanpin.keyHint),
                    Item(.xiaoheKeys, TrialGuide.Scheme.xiaohe.title, TrialGuide.Scheme.xiaohe.keyHint),
                    Item(.weiruanKeys, TrialGuide.Scheme.weiruan.title, TrialGuide.Scheme.weiruan.keyHint),
                    Item(.schemeExamples, "试试当前方案", scheme.schemeNote,
                         examples: scheme.examples.filter { $0.steps.count == 1 }.flatMap(\.steps)),
                ]
            case .punctuation:
                return [
                    Item(.punctuation, "按标点键", "按整句话的语言决定。中文、日语句子用全角，英文句子用半角。组字时先上屏首选，再输入标点。"),
                    Item(.commaCycle, "在底行显示「中」时快速连按逗号",
                         "刚输入的逗号依次换成\(TrialGuide.commaCycle.map { "「\($0)」" }.joined(separator: "、"))。"),
                    Item(.longPressComma, "长按逗号", "弹出更多标点。比如在底行显示「中」时可以选「\(TrialGuide.longPressPunctuation)」。"),
                    Item(.numbers, "点底行的「123」", "打开数字和符号。「.」和「。」各有一个键，按哪个就出哪个。点「拼音」回到字母键盘。"),
                ]
            case .japanese:
                return [
                    Item(.romaji, "输入日语罗马字", "日语照罗马字打，写法和拼音方案无关。开启「日语候选」后点对应的词。",
                         examples: TrialGuide.japanese),
                    Item(.mandarinReading, "用中文拼音打不会读的日语汉字",
                         "汉字按当前拼音方案输入，后面的假名照常打罗马字。开启「日语候选」后点对应的词。",
                         examples: [UsageGuide.mandarinExample(for: scheme)]),
                ]
            case .partial:
                return [
                    Item(.partialSelection, "先选前半段",
                         "剩下的拼音会接着出候选。试试先选「\(UsageGuide.partialPrefix)」，再选「\(UsageGuide.partialSuffix)」。",
                         examples: [UsageGuide.partialExample(for: scheme)]),
                    Item(.undoPartial, "选完前半段后按删除键", "撤销上一步选择，恢复原来的拼音。"),
                ]
            case .privacy:
                return [
                    Item(.learning, "多次选同一个词", "选过的词之后会排得更靠前。"),
                    Item(.incognito, "在「设置 → 隐私」开启无痕模式", "键盘不会记录新的学习。"),
                    Item(.clearLearning, "在「设置 → 隐私」清除学习记录", "确认后，键盘下次弹出时清除已学到的词和选词记录。"),
                    Item(.offline, "保持完全访问关闭", UsageGuide.fullAccess),
                ]
            }
        }
    }

    private static func mandarinExample(for scheme: TrialGuide.Scheme) -> TrialGuide.Input {
        TrialGuide.Input(scheme == .quanpin ? "jianniau" : "jmniau", "間に合う")
    }

    static let partialPrefix = "中国"
    static let partialSuffix = "人"

    private static func partialExample(for scheme: TrialGuide.Scheme) -> TrialGuide.Input {
        TrialGuide.Input(scheme == .quanpin ? "zhongguoren" : "vsgorf", partialPrefix + partialSuffix)
    }
}
