# 融合输入法核心接口草案

`fusion-core` 定义平台无关的引擎 API。`fusion-session` 在引擎之上处理按键、组字、翻页和上屏。`fusion-cli` 提供 `pinyin`、`romaji`、`punct`、`candidates`、`predict`、`session` 和 `build-dict` 等子命令。`fusion-ffi` 通过动态库与静态库提供 C ABI。`fusion-playground` 是本机网页试用台，用法和反馈字段见 [试用台说明](fusion-playground/README.md)。

## Rust API

| 操作 | 接口和约定 |
|---|---|
| 创建与销毁 | `Engine::new(Settings) -> Engine<'dict>` 创建独立实例。实例由调用方持有，离开作用域或调用 `drop` 时释放。需要在同一会话中更换引擎实例时，可以用 `Engine::with_ranking_memory` 共享内存中的选词记录。 |
| 配置 | `settings(&self)` 读取设置，`update_settings(&mut self, Settings)` 替换设置。`InputMode` 支持全拼和通过方案 ID 指定的双拼，例如 `xiaohe`、`weiruan`，键位以 `data/shuangpin_schemes.json` 为准。`FuzzyPair` 逐组启用，默认全关。`LanguageOptions` 独立开关中、英、日，草案默认三语开启、中文使用全拼。日语罗马字与中文双拼方案独立。 |
| 挂载词典 | `attach_dictionaries(&mut self, DictionarySet<'dict>)` 接收已校验的词典视图。先用 `Dictionary::from_bytes` 校验每份字节，再用 `DictionarySet::new` 组合。引擎借用数据，调用方在引擎存续期间持有缓冲区或只读映射。组合时校验中文主表与二元表的词表 CRC。 |
| 查询候选 | `candidate_lanes(&self, Query<'_>) -> CandidateLanes` 返回三路各自排序且独立限量的结果。`candidates(&self, Query<'_>) -> Vec<Candidate>` 返回自动识别后的合并结果。`ranked_candidates(Query, RankingOptions)` 还返回三路原始候选与结构化解释，并接受 `forced_language` 和可选 `app_id`。总条数上限为 `0` 时合并结果为空。 |
| 分页查询 | `candidate_list(keys, context_before_cursor, RankingOptions)` 返回供分页的合并结果和三路候选。保持组字、前文、设置和选词记忆一致时，可用 `candidates::page_range` 按从零开始的页码和页长切取结果，`placements` 跟随合并结果切取。普通话生僻读音匹配另起末页。指定语言时，合并结果只显示该语言，三路仍可供调试。中文词典命中可全部翻看，整句拼接沿用有限宽度的搜索。 |
| 原样上屏 | `raw_input_candidate(keys)` 提供独立的原样候选，保留所有按键与大小写。空串返回 `None`。外壳可将回车绑定到该候选。 |
| 回传选择 | 上屏成功后调用 `record_selection(&mut self, SelectionFeedback<'_>)`，传入原按键串、选中的候选及是否允许学习。密码框、禁止学习的输入框和无痕模式传 `allow_learning = false`。记录按原始按键串区分大小写，候选所属语言开启时，最近选中的词可作为同一按键串的首选。需要按 App 学习时调用 `record_selection_for_app` 并提供与查询一致的 `app_id`，记录该 App 最近一次选中的语言。记录随引擎或会话内存释放。 |
| 上屏后联想 | `predict(PredictionQuery)` 接收本输入法刚上屏的文字、它的语言、光标前文、候选上限和 `private_input` 标志。前文可包含刚上屏的文字。外壳在继续输入或移动光标时关闭联想。 |

`Candidate` 包含 `text`（上屏文字）、`language`（语言，`Other` 可用于其他语言的借词原词）、`reading`（读音）、`source`（生成来源）、`score`（由引擎解释的分数）、`covered_keys`（按键覆盖终点）和可选的 `annotation`（例如 `〔德〕Arbeit`）。同一表记合并在最靠前的位置，`origins()` 返回同一覆盖范围内保留的语言、读音、来源和注释，选词时按语言分别记忆。外壳按返回次序显示候选。可通过 `is_english_word()` 判断首要来源是否属于英文，英文接英文的空格由外壳处理。三种语言的原始词频各自在其语言内使用。

### 分步选字

`covered_keys` 是本次查询按键串的 UTF-8 字节偏移，候选覆盖 `0..covered_keys`。例如小鹤 `xnhe` 的「小」覆盖 2 字节，整串候选覆盖 4 字节。中文候选会连同紧随其后的隔音符一起消耗。用了辅助码的候选覆盖到辅助码末尾。日语、英文补全和原样候选消费本次查询的全部按键。

每段组字用一个 `composition::Composition`。查询时将 `remaining_keys()` 和 `selected_text()` 一起传给 `ranked_candidates_with_prefix` 或 `candidate_list_with_prefix`。已选文字接在光标前文之后，用于语言判断，中文二元模型会从已选文字末尾取词。选择候选时调用 `select`，按 `Selection::Continue` 继续查余键，收到 `Selection::Commit` 时一起上屏。退格先删除选字后新打的键，再撤销最近一次选择，恢复原按键。`enter` 返回已选文字加原样余键。`cancel` 清空组字。

成功上屏后用 `record_composition` 回传。两段及以上的中文候选可形成会话用户词，按输入方案和完整的原按键串匹配，并排进前三。用户词最多保留 256 个，使用权重每 30 分钟减半。密码框等私密输入传 `allow_learning = false`。

### 共享按键会话

用 `fusion_session::Session` 保存当前输入框的按键状态。调用 `Session::key` 时传入引擎、按键、修饰键、组字起点前的文字和是否允许学习。空闲时传光标前文，能读到空串时传 `Some("")`，读不到时传 `None`。返回的视图包含按键是否被消费、上屏文字、已选文字、余键、当前页最多九项候选及翻页和语言状态。用 `needs_kana_note` 判断候选是否需要注读音。含汉字且有假名读音的日语候选显示完整读音，外来语原词注释优先。

`Session::select` 用当前页从零开始的下标点选。局部选字更新组字，选完整串时才返回上屏文字并按权限回传选词。切换输入框、移动光标或失去焦点时调用 `clear`。更换引擎设置或词典后用 `refresh` 重查第一页，已局部选择的文字会恢复为原始按键。`Ctrl+.` 在跟随语言与总是全角之间切换，外壳可读取视图中的新模式并保存到自己的设置。

英文候选在需要时把空格加到本次上屏文字的开头。可读前文以末尾的 ASCII 字母为准，读不到时沿用会话对上次英文选词的记录。宿主使用返回的上屏文字插入文本即可。

`Session::set_english_mode` 切换直输状态。切换时，尚在组字的原始按键随 `commit` 返回，保留原大小写。纯英文状态下，文字和半角标点由宿主的键盘布局输入。`clear` 保留当前模式。宿主负责识别单按 Shift。

需要连按切换时，用 `Session::key_with_punctuation`，首次用 `Track`。若物理键相同、仍在设置的时间窗内，且光标紧跟未被改动的标点后，传 `Continue`。宿主按 `delete_before` 的 Unicode 标量数替换前一个标点，并用 `punctuation_suffix` 跟踪本次上屏的尾部。关闭功能时传 `Disabled`。

需要在确认文档写入后才学习的 Rust 外壳，可用 `prepare_key` 或 `prepare_select` 计算操作，在写入成功后调用 `learn`。Windows TSF 使用这组接口。

从项目根目录加载环境脚本后，可逐键回放。候选编号从 1 开始，命令输出包含每步的两段组字、当前页、候选和上屏文字。

```sh
cargo run -p fusion-cli -- session 'zhongguo{space}' 'made{tab}{pgdn}{esc}'
cargo run -p fusion-cli -- session --scheme xiaohe --dict fixtures 'xnhe41'
```

### 自动纠错

`Settings::autocorrect` 默认开启。全拼按音节尝试换序、加减一个字母和 QWERTY 邻键替换，整串最多两处且两处间隔至少四键。完整韵母写法（如 `duei` → `dui`）几乎免扣分。普通纠错在原输入有完整读法时只为常用整词预留页尾。中文代价由 `ranking.chinese_autocorrect_penalty` 配置，默认每处 1024/1024 个自然对数单位。英文只查编辑距离为一的词典整词，三键输入只尝试换序。双拼和日语读法保持原有解析。

纠错候选的 `source` 为 `Autocorrect`，`reading` 是纠正后的读音或拼写，`covered_keys` 仍覆盖原输入，`annotation` 给出修改的片段。语言置信度依据原输入生成。可用 `fusion-cli candidates --explain --no-autocorrect KEYS` 对照关闭后的结果。

### 标点

`Settings::punctuation_mode` 默认是 `PunctuationMode::FollowLanguage`，另有 `AlwaysFullwidth` 和供既有调用使用的 `AlwaysHalfwidth`。`punctuation::punctuate(key, context, &settings, state)` 返回上屏文字、光标前要删的 Unicode 标量数 `delete_before`、标点语言、判断理由和 `next_state`。外壳应用删除与插入后再保存返回的状态。

跟着语言模式下，标点按当前句子的语言决定。中文、日语句子用中文标点，英文句子用半角。换行、句末标点以及英文句末的半角句点分隔句子。数字、空白、半角标点和 emoji 不参与语言判断。中日文字和拉丁字母混排时默认用中文标点。英文句子须以拉丁字母开头，含常见英文虚词，且英文单词数至少是中日文字数的一半；句中有「的、了、是、很、这、我」等中文虚词时，英文单词须多于中日文字，例如「This Is Us 很好看」按中文。句中有「，」「（」「《」等中文标点时用中文标点。当前句子没有文字时，依次回退到前面最近有文字的句子、上一次上屏的语言和中文。反斜杠键 `\` 在中文标点样式下可直接输入「、」。

总是全角模式下，英文句子和数字后的标点也用全角。没有中文映射的 ASCII 标点使用对应的 Unicode 全角形式。会话的纯英文直输使用半角标点。

在设定的时间窗内连按逗号键，依次得到「，」→「、」→「,」→「，」。跟随语言模式的英文句子从「,」开始同一循环。其他具有两种形态的标点在全角与半角间切换，例如连按句点键把 `3。` 改成 `3.`。

Rust 外壳可用 `punctuation::alternate_punctuation(key, context, &settings, state, &inserted)` 计算刚插入标点的下一个形态。传入初次插入前的上下文和状态，配对引号可保留这一次的开合位置。返回值的 `delete_before` 为刚插入标点的 Unicode 标量数。没有其他形式或处于总是半角模式时返回 `None`。外壳负责确认键位、时间窗口和光标位置，并在成功替换后保存新状态。

| 入参 | 含义 |
|---|---|
| `Context::before` | 光标前的文字。读不到时传 `None`，读到空文档时传 `Some("")`。配对引号读取当前段落末尾最多 500 个字符。 |
| `Context::last_language` | 本输入法上一次上屏的语言。没有记录时传 `None`。 |
| `Context::candidate_language` | 这次按键触发的候选上屏语言。中文和日语候选按句末两个中日文字计入，英文和 `Language::Other` 候选按一个普通英文单词计入。当前句子没有文字时直接用候选语言。前文仍用于配对引号。 |
| `State` | 外壳保存单、双引号开合状态，供读不到前文时使用。仅当光标前紧邻的 ASCII 空格确由输入法插入时，设置 `automatic_space`。英文标点可要求删除该空格。 |

组字时在追加按键之前调用 `punctuation::composition_action(key, keys, &settings)`。遇到 `SchemeKey`、`PinyinSeparator`、`AuxiliaryGuide`、`RomajiLongVowel` 或 `Verbatim` 时继续组字。数字键返回 `CandidateSelection`。遇到 `Punctuation` 时，如果有首候选，先上屏并把它的语言传给 `punctuate`。某个标点键先触发原样输入时，追加之后再查询候选。识别为网址或邮件地址的组字，合并候选只给一条原样文字，与三语开关无关，三路候选为空。大小写保持原样。

```text
cargo run -p fusion-cli -- punct --before 我们 --key ,
cargo run -p fusion-cli -- punct --before 東京 --last-language ja --key ,
cargo run -p fusion-cli -- punct --before 共3 --key .
cargo run -p fusion-cli -- punct --before "hello " --automatic-space --key ,
cargo run -p fusion-cli -- punct --last-language ja --single-open --key "'"
cargo run -p fusion-cli -- punct --compose www --key .
cargo run -p fusion-cli -- punct --compose n --scheme weiruan --key ";"
cargo run -p fusion-cli -- punct --compose nihao --candidate-language zh --key ,
cargo run -p fusion-cli -- punct --before カナ --halfwidth --key "["
cargo run -p fusion-cli -- punct --before hello --fullwidth --key ,
```

### 候选查询

- 中文用音节格查词，按覆盖范围划出词边。完整模糊读法和精确读法同档，简拼和未完成音节各自保留较低的档位。整句分数为词频的自然对数之和，加上相邻词的二元得分，再减去每个模糊音节的惩罚。精确读音的二元得分取 Witten–Bell 插值概率与一元概率之比的对数，两三个音节权重为 1，更长为 0.6，每个词另扣固定代价。没有新版二元模型、读音不精确，或四至七个音节整串命中普通词条时，改用 `ln(1 + 二元计数)`。四音节以上的普通整词（每十亿 100 以上）排在组句之前。分数相同时优先采用较少模糊音节的读法，随后按表记和读音稳定排序。相同表记仅返回一次，模糊候选的 `annotation` 记录实际使用的组，例如「模糊音 z/zh」。按键带有效辅助码时，匹配部首码前缀的单字优先。解码对每个位置、每档精度保留有限的路径，简拼和未完成音节的整句搜索限制在最便宜的可解析路径附近。
- 默认简体模式在中文解码前排除 Unihan 标记的繁体专用字。保留简繁共用的字，例如「乾」「著」。分页查询也可用完整读音 `xian` 输入指定生僻字「鱻」。`Settings::chinese_script` 预留繁体选项。
- 每次最多展示三条自动组句。保留得分最高的组句。其余组句须在首条的对数分差以内，每个单字段须达到常用字频率。含单字段且不足四个音节的组句还须至少有一对相邻段达到二元计数门槛。已知日本国字从自动组句中排除。模糊音、简拼、辅助码和自动纠错使用同一组门槛。词典整词、用户词和整串选词记录照常参与排序。
- 多音节读音完整时，保留原先按分数排出的前三个完整候选。接着按分数排剩余组句及达到 `RankingConfig::chinese_common_word_ppb`（默认每十亿 400）的精确普通整词。带人名标记的词有基础词库证据就视为普通整词。随后给最多两个前缀词留位，先出一页首音节常用单字，再给出其余整词，然后继续出常用单字和剩余前缀。人名保留位用首页的单字、前缀或空位，首页已经出现的人名只显示一次。五音节以上优先显示两音节前缀词。简拼、未完成音节、全拼单音节和辅助码沿用各自的规则。中文候选中的日本字形和部首排在同音节的中文单字之后，包括低频单字。
- 双拼按键同时匹配字母缩写和词频达到每百万 10 的精确普通整词时，整词优先，缩写释义排第二。整串选词记录和用户词仍优先。
- 日语查询整词读音、混打、外来语、读音前缀及长音别名，再用语料词频和匹配代价排序。无语料支持且表记等同读音的词条由假名兜底统一提供，独立拉丁表记交给英文路。兜底默认平假名在前，含外来语专用假名或「ー」时片假名在前。普通话生僻读音匹配在常规候选及假名兜底之后，语言识别不计此类命中。手动切到日语可浏览无语料证据的纯拼音词。
- 英文路先查整词，再按词频给至少三个字母的前缀补全。分页查询的自动模式显示完整词、省略撇号的缩写和已匹配外来语的原词。切到英文后，补全在整词之后。含大写字母的多键输入可显示原样，回车随时可原样上屏。限量接口在中日均无候选时仍可提供英文补全。
- 中文长词联想默认开启。至少两个完整音节可匹配更长的词典读音，词频须高于 `Settings::prediction.long_word_min_frequency_ppb`，默认每十亿 2000。预测人名还要求已输入至少一半音节。第一页最多一条联想，占可用的末位。普通整词占满首页时省略联想，已有精确词和达到二元门槛的精确组句保留原位。该候选的来源和排序解释均标记为长词联想，语言识别不使用它。

```text
cargo run -p fusion-cli -- candidates --dict fixtures chengri
cargo run -p fusion-cli -- candidates --scheme xiaohe --dict fixtures igri
cargo run --release -p fusion-cli -- candidates --dict full zhongguo
cargo run -p fusion-cli -- candidates --dict fixtures --explain --context "これは日本語です。" made
```

用 `fusion-cli eval --set <测试集> --scheme xiaohe --dict full --dict-dir <留出词典> --zh-compositions` 评估分页。它在中文两至六音节的精确读法中统计前五页的组句数和含低频字的组句数，同时统计首音节字频前十的常用字排名、缺失数和前三页命中数。统计低频字时检查整个候选词面，便于与旧引擎比较。单字另报告一组排除后置字形和部首的排名及缺失数。

### 上屏后联想

外壳通过 `Settings::prediction.after_commit` 启用上屏后联想。核心和 C ABI 默认关闭，手机外壳应在初始化设置时开启。密码框、禁止学习的输入框和无痕模式统一设置 `PredictionQuery::private_input = true`，查询返回空列表且跳过记忆。

每次查询只用上屏词所属语言。英文按上屏末词查找，中日可结合光标前面相邻的文字寻找更长的已知前词，遇到标点或空格停止。简体中文联想过滤繁体专用字。日语联想过滤「ござい」、末尾停在促音的汉字活用形及「よろしく → 伝え」。分数是该前词的已收录后继条件概率加会话记忆分。后一个词上屏成功后，调用 `record_prediction_selection` 并传入原查询和实际选择。每个引擎最多保留 256 个同语种词对。使用次数上限为 32，权重每 30 分钟衰减一半。

```text
cargo run -p fusion-cli -- predict --after 我们 --lang zh
cargo run -p fusion-cli -- predict --after ありがとう --lang ja
cargo run -p fusion-cli -- predict --after thank --lang en
```

`predict` 默认用测试样本，`--dict full` 使用缓存词典，`--dict DIRECTORY` 可指定另一份编译产物。编译好的词典由只读映射访问，请用文件替换方式发布更新。`--repeat 10000` 输出预热后的单次查询计时。`--eval TSV` 用 `previous / next / count` 三列评估前五命中率，命中率按留出集实际词对出现次数加权。

### 语言识别与排序

每路先按本语言规则产生候选与命中证据。引擎取最靠近光标的一段文字判定上下文，含假名的连续假名和汉字段归日语，纯汉字段归中文，拉丁文字归英文。强制语言有候选时优先，其次是当前按键串的选词记忆。自动排序优先保留完整中文词和有证据的整句。常用英文整词优先于日语前缀、缺乏独特拼写的日语读音和中文单字拼凑。首选语言的候选连续排列，其他语言的完整命中可在前 3 各保留一项，短音节有空位时保留单拍平假名。

全拼单打 `e` 或 `o` 按完整音节和词典命中计分，默认中文居首，第一页也给「え」或「お」留位。完整词典词里的 `e`、`o` 正常计分，组句时独立成词的单键 `e`、`o` 仍按弱证据处理。日语或英文居首时，如果中文有整串词典命中，第一页有至少两个位置就会保留中文候选。

在自动排序中，只有非标准罗马字别名能解释输入时，日语一路不加前文分。有完整的单个中文音节和中文候选时，中文在首页优先，别名读出的日语最多占两项。全拼或小鹤在「これは」后输入 `ci`，优先显示「次、此、词」等中文，仍可选「し」。标准罗马字 `shi` 和 `si` 继续使用日语前文加分。

纯拼音匹配的日语不获得整词或混打分。它与当前中文页中已有的对应日文字形一起放在页尾，第一页最多两项。对应字形由 Unicode 17.0.0 Unihan 与 OpenCC 1.1.9 生成，默认九项一页。日语前文或手动切日语时可将纯拼音匹配提到首位。使用 `python tools/data/build_all.py --step han-variants` 重新生成字形表，来源和许可见 [数据清单](../data/sources.json)。

`Settings::ranking` 集中管理默认分值和门槛。CLI 和网页共用 `RankingExplanation`。它包含每种语言的得分和信号、首位原因，以及跟合并候选逐项对应的 `placements`，例如整词保底、外来语配对和纯拼音日语页尾。用 `--explain` 查看合并结果，`--context` 重放有前文的输入。

| 配置项 | 默认值与用途 |
|---|---|
| `chinese_margin` | 12 分。无强信号时，外语须领先超过这个分差。 |
| `foreign_tie_break` | 同分日语先，可设为 `ForeignTieBreak::EnglishFirst`。日英均整词命中且中文缺乏完整读法时，日英以相同的整词分起算。 |
| `context`、`uppercase`、`distinctive_spelling` | 48、90、26 分，分别用于前文、大写和可区分语言的拼写。 |
| `dictionary_word`、`common_word_bonus` | 整词 28 分，语言内常用词另加 8 分。中文用 `chinese_common_per_million`（100）设阈值，英文用 `english_common_frequency`（1000）设阈值。日语置信度继续使用命中类型，T05c 词频用于日语路内部排序。 |
| `chinese_sentence`、`japanese_mixed`、`prefix` | 中文精确整句 22 分，日语混打命中加 6 分，前缀 2 分。英文路出现对应外来语原词时也使用前缀分。 |
| `chinese_fuzzy`、`chinese_auxiliary`、`chinese_weak_vowel`、`chinese_initial` | 12、8、5、3 分，分别对应模糊音整句、辅助码、依赖零碎 `e/o` 的读法和简拼。 |
| `chinese_fuzzy_word_penalty` | 模糊音整词命中比同等词频的精确命中少 10 个置信度分。 |
| `chinese_fuzzy_penalty` | 中文路每个模糊音节扣除 32/1024 个自然对数单位。 |
| `full_pinyin`、`legal_shuangpin`、`complete_romaji` | 7、2、4 分，分别用于完整全拼、合法双拼、完整罗马字。 |
| `app_habit`、`letter_pattern` | 5、1 分，分别用于已记录的 App 习惯和常见英文键序。 |
| `chinese_composition_min_bigram` | 默认 30 次。精确组句含至少两个多字词且单字片段未过半，或有相邻片段的二元计数达到门槛时按整句计分。 |
| `chinese_composition_limit` | 自动组句上限，默认 3，可在 0～3 之间设置。 |
| `chinese_composition_max_log_gap` | 其他组句相对第一条可落后的对数分值，默认 5120，即 5 个自然对数单位。 |
| `chinese_common_character_ppb` | 常用单字频率门槛，默认每十亿 2000。 |
| `chinese_word_bigram_weight` | 默认 0。设为 1024 时，在完整命中的双字词得分中加入一倍 `ln(1 + 两字的二元计数)`。 |
| `japanese_mixed_reserve_cost`、`romaji_fallback_min_kana` | 默认 −1024、7。一般混打以语料词频判断能否占保底位。逐字对齐的精确混打及严格匹配的复合动词活用也可使用该位置。纯假名兜底越过中文拼字时需要零代价的完整罗马字读法，至少七个由多键构成的音拍（拗音算一拍，独立元音、拨音标记和长音符不计）。 |
| `reserve_slots`、`page_size`、`japanese_han_tail`、`english_prefix_min` | 默认 3、9、2、3，分别是保底范围、页大小、纯拼音日语及异体字的页尾位置数、英文补全的最短前缀。 |
| `chinese_weak_ratio` | 默认 100。额外外语词典保底可替换比本路首位低至少约两个数量级的中文候选、部分候选或缺少搭配支持的组句。 |
| `english_before_original_loanword` | 默认开启。英文整词命中且日语来自原词查表时，英文第一、片假名第二。前文语言、手动切换和选词记忆优先。罗马字读音查词仍使用日语排序。 |

#### 日语候选代价

`Settings::ranking.japanese_lane` 控制日语路。先按 `rank_cost < 0` 分组，有 T05c 语料证据的一组在前。组内代价越小越靠前，按下式计算。

```text
基础代价 = round(-1024 × ln(1 + (-rank_cost / 1024)))  有语料证据
基础代价 = rank_cost 整除 32                           无语料证据
组内代价 = 基础代价 + 匹配惩罚 + parsing × 解析代价
```

精确罗马字惩罚为 0。默认 `mixed` 为 256，`loanword` 为 512，`loose` 为 4096，`prefix` 为 9216，`parsing` 为 384。解析代价沿用罗马字与混打所用的路径代价。有语料证据的长音别名至少排在所有有语料证据的精确读音之后，语料常见的别名可以排在缺少证据的罕见精确词前。平分时按匹配类型、解析代价、原始 `rank_cost`、读音长度和表记稳定决胜。

#### 下一个音节只打声母

全拼和双拼会在中文候选中优先给出前面音节打全、末尾只打声母时命中的常用词。例如小鹤、微软 `wft` 出「问题」，全拼 `zhongg` 出「中国」。全拼支持 `zh`、`ch`、`sh`，以及用撇号分隔的零声母首字母，例如 `fang'a`。双拼跟随方案的零声母键。已经完整命中的词保留原顺序。

词频门槛是百万分之 10，按词典词频选首项。次选的频率达到首项的 80% 时，中文路先留三个开头候选，再给次选一个位置。人名和低频词沿用原排序。没有合格整词且至少四个音节时，沿用整句解码，按常用词和搭配证据筛选。辅助码命中的字先排，随后给常用词。成功上屏后，已确认的单字选择按当时的按键串记忆。

自动模式仍按现有语言证据判定首选。常见英语整词重码时，中文词可以进首页，例如全拼 `went` 的「问题」。全拼纠错跟在能直接读通的同语言候选后。

用 `python -B -m tools.data.verify_next_initial_words <旧 release-cli> <新 release-cli> <报告目录>` 比较三套方案的首选和首页命中率。探针沿用常用词的基础词库和频率采样规则，末音节只打声母，默认每套方案 6,000 条。

### 拼音解析

`Engine::parse_pinyin<'a>(&self, keys: &'a str) -> Result<Lattice<'a>, ParseError>` 按 `Settings::input_mode` 解析原始按键。结果借用按键串，音节使用小写拼写，`v` 表示 `ü`，例如 `lv`、`nve`。使用未知双拼方案，或启用辅助码时引导键无效或已被占用，会返回配置错误。双拼方案和音节表内嵌在核心库中。

`Lattice::edges_from(start)` 返回从指定字节位置出发的边。每条 `Edge` 的 `[start, end)` 覆盖原按键串中的输入范围。全拼的 `'` 强制形成边界，可用 `Lattice::next_offset(&edge)` 越过隔音符继续遍历。有隔音符时，恰好是一个完整音节的分段仅保留完整读法，包括其中完整音节的其他切分。末尾允许保留一个隔音符，等待下一音节输入。

| `EdgeKind` | `Edge::syllable` 的含义 | 代价 |
|---|---|---:|
| `Exact` | 完整还原的音节 | 0 |
| `Fuzzy` | 按已启用的组扩展出的合法音节 | 1 |
| `Initial` | 全拼简拼的声母，例如 `z` 或 `zh` | 3 |
| `Incomplete` | 与末尾输入匹配的完整音节写法，双拼按首键匹配 | 4 |

`Lattice::top_paths(limit)` 返回最多 `limit` 条覆盖整串按键的 `Segmentation`，可以以未完成音节结尾。路径按各边代价之和、边数从小到大排列，同分同边数按生成顺序输出。空输入或无法覆盖整串时结果为空。全拼 `z`、`c`、`s` 同时可作为 `zh`、`ch`、`sh` 的简拼，通过 `Settings::pinyin.expand_retroflex_initials` 关闭这组简拼匹配。

`Settings::fuzzy_pairs` 默认全关，选项逐组双向生效。一次扩展可同时使用一组声母和一组韵母，整音节互换也以原音节为起点。全拼允许通过已启用的一组声母替换将非标准写法直接还原为合法音节，例如 `fuan` → `huan`。同一按键范围有相同读法时保留代价较低的边。

`Settings::pinyin.auxiliary` 默认关闭，引导键默认 `[`。启用后，全拼以引导键引入末尾 1～2 个小写字母，双拼可直接在完整音节后输入。辅助码挂在该音节的 `Edge::auxiliary` 上，含原串中的 `phonetic_end` 和辅助码 `keys`，路径代价额外加 1。双拼仍保留末尾按普通音节或未完成音节解析的路径。引导键必须是未被占用的可见 ASCII 键，排除隔音符。

```text
cargo run -p fusion-cli -- pinyin --scheme quanpin --limit 2 xian
cargo run -p fusion-cli -- pinyin --scheme xiaohe --fuzzy z-zh,an-ang --aux ycj
```

### 罗马字解析

`romaji::parse(keys: &str) -> Result<Vec<Reading>, ParseError>` 接收完整按键串，识别 ASCII 大小写字母，拼写与中文输入设置独立。空串返回空列表。读不通时返回 `ParseError::offset` 和 `character`，分别是所有解析分支能到达的最远 UTF-8 字节位置和该处原字符。

| `Reading` 字段 | 含义 |
|---|---|
| `hiragana` | 平假名读法，长音记为「ー」 |
| `kana_spans` | 每个输出字符对应原串的半开字节区间。例如 `kya` 的「き」「ゃ」都对应 `0..3`，促音占第一个辅音键的区间 |
| `incomplete` | 未完成的尾部字节区间。例如 `kak` 给出「か」和 `2..3`。`kan` 提供「かん」预览，最后的 `n` 同时属于对齐区间和未完成区间 |
| `cost` | 各段代价之和。标准拼写和常用外来语拼写为 0，较少见的拼写为 1，次选拨音切分额外加 2，未完成尾部加 4 |

`parse` 默认返回最多 16 条读法，按总代价从小到大排列。同代价按转换分支的原有顺序排列。需要指定上限时，可调用 `romaji::parse_with_limit(keys: &str, limit: usize)`。`limit` 为 `0` 时仍校验输入，成功时返回空列表。

`n'` 和无需借给下一个音节的 `nn` 表示完整拨音。`konnichiha` 可将第二个 `n` 留给 `ni` 或由 `nn` 整体产生「ん」。`kanyuu` 同时给出「かにゅう」和「かんゆう」。单独的末尾 `tch` 预览为「っち」，其中 `ch` 仍标记为未完成。首个假名之后可用 `-` 输入长音，包括输入末尾。

`romaji::hiragana_to_katakana` 和 `romaji::katakana_to_hiragana` 转换全角假名，包括常用小假名、反复记号和浊音ワ行。其他文字、半角片假名和长音符保留原样。

#### 宽松匹配键

`romaji::loose_key(kana: &str) -> String` 接受词典假名或 `Reading::hiragana`。它将片假名统一为平假名，去掉「ー」，并折叠前一音拍之后表示延长的独立元音。相同元音，以及 `お` 段后接「う」、`え` 段后接「い」，都按长音折叠。拗音和外来语音拍以末尾小假名确定元音，如「ぴゅ」按 `う` 段处理。碰到「ん」「っ」或标点时重新判定元音。

| 词典假名 | 罗马字输入 | 宽松匹配键 |
|---|---|---|
| コンピューター | `konpyuuta`、`konpyu-ta-`、`konpyuta` | こんぴゅた |
| コーヒー | `koohii`、`kouhii`、`kohi` | こひ |

该键也会合并「おばさん」与「おばあさん」、「とり」与「とおり」，以及可能跨词素的 `おう`、`えい`。外来语与日语词典均可按该键查找。日语索引收录折叠后键值变化的读音，原串也有长音时会补查折叠后的精确键。整串罗马字可转换时才查日语别名，末尾转为「ん」的 `n` 也可查询。

```text
cargo run -p fusion-cli -- romaji konnichiha
```

## 词典与 iOS 键盘扩展

`dictionary::Dictionary::from_bytes(&[u8])` 借用只读字节，检查文件头、段表和表宽后返回可复制的视图。查询时再检查所访问的偏移量、行号、字段和 UTF-8。调用方可使用内存映射，并负责在视图、迭代器和结果的整个生命周期内保持底层字节有效且不可变。同一进程的多个实例可共享只读词典。查询结果中的字符串直接借用映射，调用方可对迭代器用 `take` 限制取回的条数。

iOS 键盘扩展可按已开启的语言映射所需文件，挂到一个引擎或多个独立引擎上。C ABI 支持库管理的映射，也支持借用外壳管理的映射。CLI 和试用台使用 `DictionaryData` 持有已校验的字节，查询时借用视图。

| 词典 | Rust 查询 |
|---|---|
| 中文 | `zh_exact` 接收完整音节编号序列，`zh_last_prefix` 接收已完成的音节编号和末音节的拼写前缀。两者都匹配相同的音节总数。用 `pinyin::SyllableId::from_spelling(edge.syllable)` 将解析边转换为编号。 |
| 中文简拼 | `zh_initials(&["z", "g"], true)` 匹配「中国」。第二个参数控制 `z/c/s` 是否也匹配 `zh/ch/sh`。明确输入 `zh/ch/sh` 时匹配对应声母。零声母音节以首字母查找。 |
| 中文二元 | `zh_bigram(previous, next)` 返回 T05 的计数作为分数。可从中文查询结果取得词 ID，也可用 `zh_word_id` 按词面查找。使用前比对中文词库和二元词典的 `vocabulary_crc()`。 |
| 日语 | `ja_exact`、`ja_prefix` 接收平假名，`ja_loose` 接收 T04 宽松键并返回索引中的长音别名。结果含表记、读音、词性、活用类型、活用形、原形、Sudachi 成本和 `rank_cost`。 |
| 汉字读音 | `kanji_mandarin` 接收一个字符，返回音节编号迭代器。已收录且缺少可用读音的字返回空迭代器。 |
| 日语混打 | `ja_mixed_exact` 接收混合拼音编号和假名的二进制键，返回表记、日语读音、Sudachi 成本、`rank_cost`、普通话生僻读音标志及逐字对齐标志。按键转换和查找由引擎完成。 |
| 外来语 | `loanword_by_loose_key` 接收 T04 的宽松键，`loanword_by_kana` 可从假名现算该键。`loanword_by_original` 接收小写原词，保留变音符。结果保留原词原样。 |
| 英文 | `en_exact`、`en_prefix` 查询词面和词频。 |
| 辅助码 | `auxiliary_code` 按字符返回辅助码字符串。 |
| 英文、日语二元 | `bigram_followers` 按前词表记查询，依次返回候选表记、语料计数和该前词的已收录总计数。 |

### 编译默认词典

加载 `scripts/env.ps1` 或 `scripts/env.sh` 后运行 `cargo run --release -p fusion-cli -- build-dict`。从 `FUSION_IME_HOME/build/` 读取 T05/T05b/T05c 的 TSV 和同名 `.meta.json`，写到 `FUSION_IME_HOME/dict/`。优先使用合并中文表和 UniDic，缺表时可用 AOSP 和 WOLD。WOLD 补来源语言及未收录的标准片假名和小写原词组合。外来语索引只收现代全角假名变体，保留长音符。编译器要求各输入标记 `bundle_ok: true` 且带许可摘要，来源和统计写入元数据段。

现代中文常用词以 [自编回归词表](../data/zh_modern_words.tsv) 为输入。运行 `python -B -m tools.data.zh_modern_words <基线构建目录> <独立缓存目录>`，再将 `FUSION_IME_HOME` 临时设为独立缓存目录并运行 `build-dict`。构建保留基线中文词条和权重，只追加缺少的词及对应读音。如果基线的日语词典来自不同构建批次，可从该基线复制编译好的日、英和辅助码词典，中文主表和二元词典则须成对使用新产物。

公众人物姓名取自 Wikidata CC0 结构化数据。按 P31 = Q5 和 sitelinks 数分段下载，三语门槛见 [数据来源](../data/sources.json)，所收词条及来源编号见 [人名表](../data/famous_people.tsv)。中文优先用简体标签，回退到中文标签时用 OpenCC 转简体，保留译名中的间隔号。读音优先使用姓氏规则和可确认的词组读音。日语先用人物 P1814 或核对过表记的姓、名 P1814。其余日文标签和原语名（P1559）按表记拆成两段，用 Wikidata 和 SudachiDict 的姓、名条目拼读音。只有一组假名能按平文式罗马字与该人物的英文名称或转写吻合时才收录，核对时接受长音异写、姓名顺序、连字符和大小写差异。补入的人名通过完整输入匹配。中文常用同音词保留优先级，英文支持连写小写并保留原名写法。

在已加载环境脚本的工作区运行 `python -B -m tools.data.famous_people stage <基线构建目录> <独立缓存目录>`。基线应包含正式版配套的中文、日语和词频 TSV。临时将 `FUSION_IME_HOME` 指向独立缓存目录，运行 Release 的 `fusion-cli build-dict` 和 `fusion-cli verify-dict`。中英文主词典沿用版本 1，中文的人名标记位于词频尾数，日语和英文的人名使用单独的键前缀。新引擎可读取 T66 的版本 2 中英文词典以及旧版正式词典。中文主表与二元词典成对更新。

#### 中文补词与同音词校准

运行 `python -B -m tools.data.zh_common_frequency <基线 build 目录> <独立缓存目录> --cli <Release fusion-cli>`。基线 `build/` 和 `dict/` 应来自同一次构建，可用 `--dict-dir` 指定对应词典。脚本从锁定的 Google Books 简体中文 1-gram 快照累计 1990–2019 年无词性标签的词次和卷次，使用 Jieba 的词条和词频，以及已有的拼音词表。

用 Unihan 17.0 的普通话读音字段判断逐字拼写是否唯一。经全汉字、词性、简体字形和三套方案音节检查的单读音多字词，可以按任意正词频进入补词流程。排除纯汉字数字、人名类、地名类、机构名类、数量类和非词项。多音字词使用已知的词组拼写，或在通过词条证据门槛后选 Unihan 也收录的主读音。可能与外语重码的词，先用旧词典对照三套方案的首页，对已有外语词命中且中文同音词较少的组延后收录。

新增词使用与 AOSP 共有词的对数频率拟合。逐字注音和低证据词使用低权重上限，语料稀疏的方位词、虚词和已有词的多字扩展进一步限权。有普通同音词时同时限制原始词频和含两字内部字对分的权重。已有词的校准要求两份词频分别达到倍率门槛，保护基线常用词探针的首选。单独复核的词与理由列在 [zh_common_words.tsv](../data/zh_common_words.tsv)。将 `FUSION_IME_HOME` 临时设为独立缓存目录后运行 `fusion-cli build-dict`。中文二元训练 TSV 随基线复用，二进制二元词典随新的词 ID 编译。

用 `python -B -m tools.data.verify_common_coverage <Release fusion-cli> <基线缓存目录> <重建缓存目录> <本机输出目录>` 比较三套方案。两份参照分别是可选的本机雾凇基础词表和 Google Books 无标注词频。后者也参与构建。探针要求词条在 Jieba 有受支持词性，读音须符合宽松许可拼音数据。每个读音只保留参照中权重最高的词。取前 3,000 个读音，再从第 3,001 至 30,000 名用种子 20261210 抽 2,000 个。输出首选、首页其余位置、缺词、缺读音以及已收词但未进首页。雾凇路径默认是 `FUSION_IME_HOME/raw/t01/rime-base.yaml`，可用 `--rime` 指定，缺文件时打印提示并继续。探针结果留在项目外的本机缓存。

自动新增词的读音只靠逐字拼接、Jieba 计数低于 20、Google Books 卷次低于 20 时，在来源栏附加 `;whole-input-only`，来源编号和许可证沿用原值。编译器把标记写入中文 v1 已有的整串标记位。独立候选需要完整精确拼写。简拼、模糊音、长词提示和纠错略过这类词，英语整词可以超过只有弱证据的中文。四到七音节的精确整句中，弱词片段要紧邻一个有词频证据的普通多音节词，再额外扣 0.5 对数分。

T80 在 T74 的完整中文主表上复核单字。Jieba 是唯一词频来源且原词频达到每百万 2 次时，保留能由 AOSP、Unihan 的《通用规范汉字表》字段或 Google Books 1990–2019 年至少 20 卷次交叉证实的字。其余调到每百万 1.9 次，保留各读音。按引擎过滤表认定的繁体字沿用原词频。UTF-8 字节误作 GBK 解码用于独立核对，命中可能来自字节碰撞。多字词须能完整对应独立来源中的原词，且乱码词形本身只在 Jieba 有证据，才删除对应词条。

网络词、现代词及常用词复核表中可以上屏的词条，按每百万 0.5 次校正底值。保留「少见」分档，保留既有的同音词频比值和含字对加分的上限，也保留原词频顺序和整串匹配标记。遇到同音限制时沿用允许的上限。运行 `python -B -m tools.data.zh_jieba_review <T74 build 目录> <FUSION_IME_HOME/rebuild-t80>`，审核明细写入目标的 `audit/`。将 `FUSION_IME_HOME` 临时指向目标再运行 `fusion-cli build-dict`，正式词典另行保留。

#### 日常词和网络词（T81、T81b、T81c）

T81b 以 `FUSION_IME_HOME/rebuild-t81/build/` 为基线。加载 `scripts/env.ps1` 或 `scripts/env.sh` 后，运行 `python -B -m tools.data.zh_web_words build <Release fusion-cli>`，用已审词表重建 `rebuild-t81b/dict/` 和配套的 Tatoeba 留出词典。重建沿用 T81 的网络词加权、同音复核及中文二元数据。

[日常词表](../data/zh_daily_words.tsv)记录经语料复核保留的 T81 词条。[新增网页词表](../data/zh_web_words.tsv)记录语料证实的新词，词频以含该词的训练文档数为分子、训练集汉字数为分母，用旧词的对数拟合换算。弱证据词和口语整句沿用整串匹配标记。重建目录中的 `weight-changes.tsv` 记录移除、保留及新增词条。

复跑语料统计时，在 `FUSION_IME_HOME` 下的 Python 虚拟环境安装 `tools/requirements.txt` 中的 PyArrow 和 NumPy。按顺序运行 `python -B -m tools.data.zh_web_sample`、`python -B -m tools.data.zh_web_frequency prepare`，再用 `count train --review <T81 原日常词表>` 和 `count holdout` 分别统计。固定的 FineWeb-2 提交、分片、行组与校验信息见 `data/sources.json` 和 `data/sources.lock.json`。样本及清洗中间产物保存在 `rebuild-t81b/`。运行 `python -B -m tools.data.zh_web_words --daily <T81 原日常词表> review` 生成按频率排列的审词表，逐批填入决定后用 `export` 生成词表。运行 `python -B -m tools.data.verify_zh_web_readings` 可独立导出子串差异、常见单字读音差异及固定种子的 500 条样本。

T81c 以 `rebuild-t81b/build/` 为基线，词表是 `data/zh_debris_words.tsv`，找词和审词的步骤见 [评测说明](../tools/eval/README.md)。重建命令是 `python -B -m tools.data.zh_debris_words build <Release fusion-cli>`。构建最后一步读取 [读音修正表](../data/zh_reading_fixes.tsv)：`替换` 把错误读音改正，`补充` 给同一个词加第二个读音，词频不变。表里的条目在词库中找不到时构建会停下，避免修正悄悄失效。

用 `python -B -m tools.eval.web_coverage` 对照 T80、T81 和 T81b 的留出集覆盖。用 `python -B -m tools.eval.daily <Release fusion-cli> --before <rebuild-t81/dict> --after <rebuild-t81b/dict> --output <结果目录> --include-hot` 回放固定自检并保存逐条名次。将 `FUSION_IME_HOME` 指向重建目录，用 `python tools/build_notices.py --notice-path <重建目录/THIRD_PARTY_NOTICES.md>` 生成配套声明，再加 `--check` 验证。

`python -B -m tools.data.verify_evidence_ranking <correction|english> <Release fusion-cli> <词典目录> <结果目录>` 回放两类重码，并逐条输出首选冲突。纠错探针读取 T66d、T72b 覆盖样本和动宾集，`--lexicon` 指定与二进制词典配套的 TSV。英语探针合并 T09 英语样本和词典高频英文整词。前后运行使用同一份覆盖样本和相同的 `--english-count`。

更新数据时，在正式缓存环境中运行 `python -B -m tools.data.fetch_famous_people`，随后运行 `python -B -m tools.data.famous_people extract <快照统计.json>`。查询响应保存在 `FUSION_IME_HOME/raw/wikidata-t66b/` 和 `raw/wikidata-t66c/`，抓取命令加 `--offline` 可校验本地快照。`extract` 默认读取配套的 `build/ja_lexicon.tsv` 里的 SudachiDict 姓、名词条。`--fallback-audit <样本.tsv>` 按固定种子抽取 200 条用罗马字核对后补入的日语词条，`--trial-dir` 可导出供邻近门槛比较的词表。在已有 T66b 完整构建输入上只追加这批日语词条，可使用 `stage <T66b 构建目录> <独立缓存目录> --fallback-only`。

用 `python -B -m tools.data.verify_famous_people <release-cli> <报告目录> --dict-dir <待测词典目录>` 评测 [T66 回归集](../data/famous_people_cases.tsv)，加 `--cases data/famous_people_holdout.tsv` 评测 [T66b 留出集](../data/famous_people_holdout.tsv)。正式词典切换时同步更新 Wikidata 第三方声明。

中文人名按表记和读音只保留一行。已有词条保留基础词频，供组词和前缀候选继续使用。整串命中较长的已有姓名且没有普通整词竞争时，可以把姓名排在临时组词前。同音的新姓名权重低于最高基础词频的 80%，接近上限时仍随 sitelinks 数递增。新增人名不使用两字内部二元加分。整串同键时，解码器还按基础词的实际分数限制人名提权，优先保留基础词库已有姓名。首页末尾可留出最多三个人名位。英文人名匹配仍可进候选栏，但不会触发低频英语单词和日语读音的重码规则。

用 `python -B -m tools.data.verify_common_words <release-cli> <旧词典目录> <新词典目录> <报告目录>` 检查三套方案的常用词首选。默认从基础 `build/zh_lexicon.tsv` 取 2–4 字词，每个读音取频率最高的词，共取 6,000 个读音。命令列出每条首选变化，有基准首选丢失时返回非零退出码。可用 `--lexicon` 指定基础 TSV，用 `--before-cli` 复测旧引擎。

运行 `python -B -m tools.data.verify_zh_modern_words <release fusion-cli 路径> <结果目录>`，用 `FUSION_IME_HOME/dict` 里的词典测全拼和小鹤。结果包含每词输入键、首选和首页名次，首页未命中的词再检查前 512 个中文候选。两套方案首页均须命中至少 95%。要测中文词频的语料留出版本，可用对应的留出构建目录重复补词步骤。

`ja_word_freq.tsv` 必须与 `ja_lexicon.tsv` 逐行对应。完整构建缺少词频表时会警告，并使用 `Sudachi cost + 32768` 保持无语料证据组的成本顺序。测试构建要求仓库内两份配套样本。日语主词典使用 v2。混打词典使用 v3，可从 `ja_kanji_mandarin_rare.tsv` 编入生僻读音。引擎兼容读取 v2 混打词典。

日语词库构建沿 Sudachi 的辞书形 ID 判断表记。同读音、同活用类型的正规化原形提供对照。一段动词删掉词尾「る」之前的整段送假名、形容词在词尾「い」前重复读音或插入汉字时，活用形标为 `+variant`。直接指向带完整送假名原形的缩写一段动词词干也会标记。标记的词干需要 Tatoeba 二元表收录该表记与某个兼容助动词的实际接续，罗马字和混打才能继续组合。

「見つける」「降りる」等表记可以正常接续。复合动词把后半部分的一个汉字换成平假名时，例如「書き進める」写成「書きすすめる」，构建器用 `+kana-alternate` 记录这层对应关系。严格罗马字匹配的组合可以使用原有的首页保留位，语言识别分数仍使用原有证据。两个标记都在原有的活用形字段，换入新的 `ja_lexicon.dict` 才会用到新标记。完整词典回归可在设置 `FUSION_IME_HOME` 后运行 `cargo test -p fusion-cli --test candidates japanese_spelling_variants_keep_common_inflections -- --ignored`。

混打编译器按表记中的假名对齐 2～3 个汉字的动词和形容词读音。相邻汉字需要单汉字词条提供读音依据，整词只有一种对齐时才增加键。新键合并连续的假名，并保留至少一个汉字的常用中文读音。小鹤下 `iashikomu`、`sashirumu`、`iashirumu` 均可得到「差し込む」，活用沿用原有助动词接续。表记优先按语料证据排序，词频相同或双方都无语料证据时，完整汉字表记排在对应的交ぜ書き前。「引っ越す」的「っ」后接中文读音时可以显式打 `xtu` 或 `ltu`，例如 `ybxtuytsu`。

在待验证的 `FUSION_IME_HOME/build/` 准备与发布版配套的 TSV 和元数据，再用 Release 的 `fusion-cli build-dict` 生成词典。T65 的逐词回归集是 [ja_compound_verbs.tsv](../data/ja_compound_verbs.tsv)。用 `python -B -m tools.data.verify_ja_compound_verbs <release-cli> <output-dir>` 评测 `FUSION_IME_HOME/dict/`，输出三套方案的首页命中率和逐例缺失清单。六个混打首选和显式促音可用 `cargo test -p fusion-cli --test candidates japanese_compounds_keep_standard_spelling_on_the_first_page -- --ignored` 复核。

在已安装锁定依赖的项目外 Python 环境中运行 `python -B tools/data/build_all.py --step prediction`，生成 `en_bigram.tsv`、`ja_bigram.tsv`、训练归因表和英日留出集。运行 `--step prediction-zh-eval` 生成中文 FLORES devtest 留出集。随后执行 `build-dict` 编入英日二元表。旧目录可缺少两份新词典，缺表的语言仍可使用同一引擎的会话记忆。随词典分发时，请保留相关许可证与训练原句归因入口。

编译器写入暂存文件后重新读取并校验完整 CRC，再逐个以重命名发布。已打开的只读视图可继续使用原文件。调用方若同时读取中文词库和二元文件，应比对词表校验值并在不一致时重新打开，以防读取跨越发布时刻。

将词典拷到 Mac 或换入新的正式词典后，先加载 `scripts/env.sh` 或 `scripts/env.ps1`，再运行 `cargo run --release -p fusion-cli -- verify-dict`。默认校验 `FUSION_IME_HOME/dict/`，可在命令末尾指定其他目录。命令逐份计算完整 CRC，发现损坏时打印文件路径并以非零状态退出。Rust 工具也可直接调用 `Dictionary::from_bytes_verified`。

### 二进制格式

所有数值均为小端序。文件、记录和字段允许非对齐，读取时按字节解码。偏移和长度在使用前检查边界，并检查加法或乘法溢出。字符串按 UTF-8 解码。

| 文件偏移 | 字段 |
|---:|---|
| 0 | 8 字节 ASCII 魔数 `FIMEDICT` |
| 8 | `u16` 格式版本，编号 3 为 2，编号 8 为 3，其余为 1 |
| 10 | `u16` 词典编号 |
| 12 | `u32` 文件总字节数，含文件头 |
| 16 | `u32` 全文件 CRC-32/ISO-HDLC。计算时将此字段视作四个零字节。反射多项式为 `0xEDB88320`，初值和最终异或均为 `0xFFFFFFFF` |
| 20 | `u32` 中文词表 CRC，供中文主表和二元表配对。其他词典填 0 |
| 24 | 七个段描述符，每个 8 字节，依次是元数据、值池、主索引、主记录、次索引、次记录、辅助表 |

每个段描述符由两个 `u32` 组成，分别为相对文件起点的偏移及字节长度。第一个段从字节 80 开始，各段连续排列，空段长度为零。元数据段是无 BOM 的 UTF-8 JSON，`inputs` 包含 TSV 文件名、字节数和来源许可元数据，`statistics` 记录条目及处理情况。

值池包含长度前缀记录。每个池引用是相对于池起点的 `u32` 偏移，指向 `u16` 字节长度，后接相应的字节，无终止符。UTF-8 字符串和二进制键使用同一个池，内容类型由引用字段决定。音节序列由连续的 `u16` 编号组成，编号为 [拼音音节表](../data/pinyin_syllables.json) 中的零起始位置。拼音查询键和普通话读音列表的字节长度均为音节数的两倍。v1 使用现有音节顺序，重排或删除该表条目会改变磁盘编号。

索引按键的原始字节做无符号字典序排列。主索引和次索引的每行都是两个 `u32`。第一个是键的池引用，第二个通常是对应记录表中该键的首条记录行号，行号从零开始。下一键的行号是当前范围的开区间终点，末键范围到记录表结尾。精确查询可二分定位键，文本前缀查询可二分定位连续键范围。`4`、`6`、`7` 号词典在第二字段直接存单值，主记录段留空。表内行号统一从零开始。

| 编号与文件名 | 索引键和记录布局 |
|---|---|
| 1 `zh_lexicon.dict` | 主键为音节编号序列。主记录 8 字节，为 `u32` 词 ID 和 IEEE 754 `f32` 词频。次键为逐音节声母的首字母序列，零声母取音节首字母。次记录 8 字节，为 `u32` 主记录行号和 `u32` 原音节序列池引用，用于区分平舌和翘舌。辅助表每行一个词面的池引用，按词面的 UTF-8 字节排序，其行号即词 ID。 |
| 2 `zh_bigram.dict` | 主记录 12 字节，为三个 `u32`，依次是前词 ID、后词 ID、语料计数。按前词和后词 ID 的数值元组排序。 |
| 3 `ja_lexicon.dict` | 主键为平假名读音。主记录 16 字节，为 `u32` 表记池引用、`u32` 原形池引用、`u16` 活用特征行号、`i16` Sudachi 成本和 `i32 rank_cost`。原形字段的 `0xFFFFFFFF` 表示与表记相同。次键为折叠后的 T04 宽松键，次记录为 `u32` 原读音池引用和 `u32` 主记录行号。辅助表每行 12 字节，三个 `u32` 池引用依次为词性、活用类型、活用形。 |
| 4 `ja_kanji_mandarin.dict` | 主键为单字的 UTF-8。内联值为音节编号列表的池引用，可指向空列表。 |
| 5 `loanwords.dict` | 主键为按 T04 规则计算的宽松键，标准片假名和可读的假名变体可索引到同一条目。次键为原词的 Unicode 小写形式。两个索引的记录均为 4 字节条目行号。辅助表每行 28 字节，由七个 `u32` 池引用组成，依次为标准片假名、用 `\|` 分隔的表记变体、原词、原词说明、词性、来源语言和和製英語标记。 |
| 6 `en_words.dict` | 主键为单词的 UTF-8，内联值为 `u32` 词频。 |
| 7 `radical_aux.dict` | 主键为单字的 UTF-8，内联值为辅助码字符串的池引用。 |
| 8 `ja_mixed.dict` | 主键按表记顺序拼接。每个汉字为一个零字节加两字节小端拼音编号，每段假名为规范化后的平假名 UTF-8（长音保留「ー」）。主记录 16 字节，依次为 `u32` 表记池引用、`u32` 日语读音池引用、`i16` Sudachi 成本、`u16` 标志和 `i32 rank_cost`。键使用任一生僻普通话读音时，标志最低位置 1。多音字的组合全部保留，同一键、表记和读音重复时取最低 `rank_cost`，同分取最低 Sudachi 成本。 |
| 9 `en_bigram.dict`、10 `ja_bigram.dict` | 两种独立的 v1 文件。主键为前词的 UTF-8 表记。每条主记录由三个 `u32` 组成，依次是后词表记池引用、该词对计数、此组计数之和。组内按计数降序，其次按后词 UTF-8 字节顺序排列。 |

未使用的段长度为零。中文词表 CRC 采用同一 CRC 算法，按词 ID 顺序拼接每个词的 `u16` UTF-8 字节长度及词面字节计算。词表取中文词面和二元词面的并集，因此二元表中的词即使缺少可索引读音，也有对应 ID。读音中的 `lue/nue` 归一为 `lve/nve`，其余缺少编号的读音写入元数据统计。

## 用户学习记忆

Rust 调用方可用 `Engine::set_memory_file` 加载本地文件。传 `None` 关闭文件并保留内存视图。共享会话显示组字候选时，`Ctrl+Shift+1` 至 `Ctrl+Shift+9` 清除当前页相应候选的学习记录，随后重新查询。基础词典仍会提供对应候选。调用方应只在允许学习的输入框中传入学习标志。

### 本地文件 v1

- 文件为 UTF-8。首行为 `FUSION-IME-MEMORY<TAB>1<TAB>代号<LF>`，代号是 16 位十六进制数，每次写入快照加一。之后每行由八位十六进制 CRC-32（ISO-HDLC）、Tab、JSON 和 LF 组成。CRC 对 JSON 的 UTF-8 字节计算。
- `restore` 行保存一条快照记录。`learn` 行的 `at` 是一次上屏的时间，`rows` 是该次上屏的全部更新。记录包括 `selection`（按键和候选各语言来源）、`app`（App 标识和偏好语言）、`word`（方案、按键、文字、读音）。每条记录带计数和最后修改时间，时间为可带小数的 Unix 秒。选词标识为方案、按键、文字，用户词使用相同字段作为标识，App 习惯以 App 标识为键。排序继续以同一按键串最近一次选词为信号；用户词计数的半衰期为 30 分钟。
- 所有进程使用同目录的 `.lock` 文件协调访问。写入前在排他锁下合并已提交记录，再追加完整批次并同步数据。候选查询检查长度与修改时间，每隔最多 100 毫秒的活跃查询也核对文件代号，应能读到其他进程的新记录。加锁遇到正在写入的进程时，查询先用自己的缓存。尾行残缺或校验失败时跳过尾行，下一次追加前截掉它。文件中间的校验错误会报错。
- 日志区超过 256 KiB 时、或导入、删除及清除时，在同目录生成 `.tmp` 快照，完整同步后原子替换。选词、App 习惯和用户词分别最多 1,024、128 和 512 条。超上限按衰减后的权重淘汰，每条 JSON 记录上限为 2 KiB，读取的文件上限为 4 MiB。

### TSV 导入与导出

第一行为 `# fusion-ime-memory-tsv<TAB>1`，第二行为字段名，依次是 `kind`、`scheme`、`keys`、`text`、`reading`、`count`、`last_used_unix`、`language`、`app`、`origins`。文本字段按 JSON 字符串转义，中文和日文保留 UTF-8 原字，制表符和换行分别写为 `\t` 和 `\n`。不适用的字段留空。`origins` 仅用于选词记录，保存各语言来源详情。导入按记录标识合并，同一标识保留修改时间较新的版本，同一份 TSV 可重复导入。

无痕模式继续用已有记录参与排序，暂停学习、删除、清除及 TSV 文件写入或导入。上屏联想的学习数据仍由内存单独保存。

### 操作结果与存盘状态

`Engine::import_memory_report` 返回新增、合并、跳过的记录数。合并沿用较新的记录，已相同或较新的现有条目计入跳过。坏行也计入跳过，空行不计。第一条坏行返回从 1 起算的物理行号和英文原因。同一文件有好行和坏行时导入好行。表头错误、超过 8 MiB 或 4,096 条记录、只有坏行、读写失败都会中止整次导入。原 `Engine::import_memory` 保留整份 TSV 严格校验。`Engine::export_memory_report` 的成功条数是实际写出的数据行数。

`Engine::memory_status` 返回文件是否已加载、无痕开关、内存记录数和最近一次文件读写错误。记录数包含选词、App 习惯、已生效用户词和待定词。错误包含错误码、英文说明、最近失败时间（Unix 毫秒）和连续失败次数（含第一次）。外部 TSV 路径或格式错误由导入导出结果返回。

运行中读写失败时，候选排序继续使用内存视图，新学习先记在内存里。约一秒后在下一次活跃查询、会话事件或宿主定时器回调时自动重试。恢复时在文件锁下读取其他进程的最新记录，按原发生时间补写待保存的学习，成功后清除错误。无痕模式会暂停补写，退出无痕模式后继续。外壳也可以主动调用 `Engine::retry_memory`。首次加载文件失败时会保留配置路径供重试。`View::memory_status_changed` 每个会话只提示一次已观察到的状态变化，多个变化可合成一次提醒。

### 网盘文件夹同步

同步默认关闭。先用 `set_memory_file` 挂载本机日志，再用 `set_sync_folder(Some(path))` 选择一个已经存在、由网盘客户端同步的文件夹。首次设目录或加载本机日志时自动尝试同步。之后由外壳在空闲或后台定时调用 `maintain_memory`，自动扫描间隔至少五分钟。`sync_now` 可立即重试，`sync_status` 只读内存，返回上次完整成功的 Unix 毫秒时间、可用的其他设备数和错误码。按键沿用本机学习日志，网盘扫描、读取和发布均走维护接口。TSV 仍备份本机日志中的学习记录。

**同步文件未加密，会出现在用户自己的网盘里。** 内容是选词、App 习惯、用户词及其删除标记。无痕时继续读取其他设备的学习记录，暂停学习和发布。用 `set_sync_folder(None)` 关闭同步并保留网盘文件。`delete_sync_file` 删除本设备的规范文件并暂停发布，同一日志的其他进程也遵守暂停状态。外壳应记住用户的关闭选择，再次明确设定目录会恢复发布。

文件发布到 `fusion-ime-sync/devices/<设备 ID>.sync`。本机日志旁的 `<日志名>.sync-id` 保存独立随机生成的 128 位 ID、发布代号和暂停状态。每次发布增加代号，在同目录暂存、刷盘，然后在本机日志的 `.lock` 下原子替换规范文件。每份文件至多 4 MiB，外形为 `FUSION-IME-SYNC<TAB>1<LF>`、八位十六进制 CRC-32（ISO-HDLC）、Tab、单行 UTF-8 JSON 和 LF。CRC 覆盖整段 JSON。JSON 包含 `id`、`version`、`deletions`、`rows`，最多 1,024 条选词、128 条 App 习惯及 512 条用户词。本机 v1 日志可额外保存 `sync` 快照帧及行内计数历史，原有日志可直接加载。

只扫描最近修改的至多 50 个其他设备文件，文件修改时间超过 365 天即忽略。mtime 和体积均未变化时复用校验过的内容，迟到的旧代号不覆盖本次运行已接收的新代号。解析要求文件名 ID、内部 ID、版本、CRC、边界和记录身份全部合法，冲突副本名称被忽略。部分写入、权限不足、目录离线及占位文件均报告状态，已验证的内存视图可继续使用。Windows 检查 Offline、Recall-on-open 和 Recall-on-data-access 属性，macOS 识别 `.<设备 ID>.sync.icloud`。外壳应取得所选目录的持续访问权，按需由 OneDrive 或 iCloud 下载文件，然后在空闲时重试。

合并在内存中按设备和记录身份进行，每台设备只发布本机产生的贡献。选词与 App 习惯对各设备计数相加，采用最新时间及内容。用户词先按 30 分钟半衰期把各设备的计数折算到最新一次使用时间，再相加，之后排序按同一半衰期继续衰减。两个设备各自观察到一次的待定词视为已确认。合并排序视图沿用三类记录容量，时间相同的记录按设备 ID 稳定决胜。

删除候选会记录同按键及词面的选词删除标记，以及同方案的用户词删除标记。清除全部会记录覆盖三类记录的标记。每项采用最新标记，标记时刻及之前的贡献失效，本机持久化移除已收到的旧贡献。同步记录保留最近 16 次增量的时间，较早的计数折成一个聚合区间。删除时刻落进已折叠区间时，舍弃整段聚合，明确晚于删除的近期增量继续计入。旧日志和 TSV 的汇总计数以已有的最后使用时间为起点。标记保留 366 天，同步视图忽略超过 365 天的贡献，本机已清理的计数不会随标记到期而恢复。删除标记区上限 96 KiB，容量用尽时删除接口返回文件上限错误。时间比较使用各机记录的 Unix 时间，时间相同以删除为准，系统钟偏差可能导致跨设备学习和删除的先后与实际操作不同。

```text
cargo run -p fusion-cli -- memory-sync --memory-file LOCAL_LOG --sync-folder SYNC_DIRECTORY
```

该命令加载本机日志并执行一次同步，输出成功时间、其他设备数、发布暂停状态及错误码。手工测试时，两台设备使用不同的本机日志，同步文件夹指向同一网盘位置。

## C ABI

从项目根目录加载环境脚本后，运行 `cargo build --release -p fusion-ffi` 生成静态库和动态库。接口以 [`fusion_ime.h`](fusion-ffi/include/fusion_ime.h) 为准。

| 操作 | 调用方式 |
|---|---|
| 设置与引擎 | 用 `fusion_ime_settings_default(sizeof(settings), &settings)` 初始化 ABI 15 设置，再调用 `fusion_ime_engine_create`。库检查版本、设置大小和 `candidate_size`，兼容 ABI 6 至 14 的结构及调用。库复制双拼方案 ID。默认开启三语。清除 `languages` 中的 `FUSION_IME_ENABLE_JAPANESE` 或 `FUSION_IME_ENABLE_ENGLISH` 位可关闭日语或英文，中文固定开启。清除 `pinyin_flags` 中默认启用的 `FUSION_IME_ENABLE_AUTOCORRECT` 位可关闭纠错。联想默认标志仅含 `FUSION_IME_PREDICT_LONG_WORD`，上屏后联想需额外打开 `FUSION_IME_PREDICT_AFTER_COMMIT`。`fusion_ime_engine_update_settings` 替换配置并保留选字记忆和会话记忆。销毁所有共享会话后调用 `fusion_ime_engine_destroy`。 |
| 标点 | `fusion_ime_engine_punctuate` 接收 Unicode 标量按键、UTF-8 前文、上次上屏语言、当前候选语言及状态标志。语言缺省传 AUTO。读不到前文时传空字节视图并设置 `FUSION_IME_PUNCT_NO_CONTEXT`。返回结构体内含字节缓冲区，按 `text_len` 读取。成功上屏后保存 `next_quote_flags`，下次按需和前文、自动空格标志一起传回。`fusion_ime_engine_composition_action` 判断组字时该键的用途。 |
| 词典 | `fusion_ime_engine_attach_directory` 按标准文件名只打开已开启语言的词典，初次挂载至少需要一份。重新开启语言时从此前挂载的目录加载对应文件，关闭时卸下对应映射。中文词表与二元词典继续校验词表 CRC。打开或校验失败时保留原配置与映射。更新磁盘词典时应替换文件。用 `fusion_ime_engine_attach_bytes` 时，调用方管理自己的字节块和映射。传空数组可卸载全部词典。 |
| 查询 | `fusion_ime_engine_query` 接收剩余按键、光标前文、已选文字 `selected_prefix`、条数上限及强制语言。第一次查询时传空的 `selected_prefix`。用 `fusion_ime_result_count` 读条数，用 `fusion_ime_result_candidate` 按索引读取候选及 `covered_keys`。选中部分候选时保留已选文字，以 `covered_keys` 切分剩余按键后再查。整串候选及原样候选覆盖全部剩余按键。上限分别应用于最终结果和三路候选。原样候选独立于上限，按键非空时有一项。 |
| 选字与解释 | 完整候选上屏后调用 `fusion_ime_engine_record_selection`，传创建该结果的引擎、列表、索引和查询所用的按键。禁止学习的输入框传 0。分步组字状态和造词由上文的 Rust 接口提供。用 `fusion_ime_result_explain` 获取调试 JSON，读完由 `fusion_ime_string_release` 释放。 |
| 共享会话 | 用 `fusion_ime_session_create` 在引擎下创建会话。`fusion_ime_session_key` 处理按键，`fusion_ime_session_candidate` 按当前页的零基下标取候选和假名读音标记，`fusion_ime_session_select` 使用同一下标点选。普通输入框传 `FUSION_IME_SESSION_ALLOW_LEARNING`，私密输入省略该位。前文不可读时传空视图并设置 `FUSION_IME_SESSION_NO_CONTEXT`。光标或焦点变化用 `fusion_ime_session_clear`，更新引擎设置或词典后用 `fusion_ime_session_refresh`，结束时用 `fusion_ime_session_destroy`。 |
| ABI 7 会话接口 | `fusion_ime_session_set_english_mode` 接受 `0`（融合）或 `1`（纯英文）。`fusion_ime_session_key_with_punctuation` 与原按键接口使用同样的按键和前文参数，另收 `FUSION_IME_REPEAT_*` 标志，返回上屏视图、替换标量数及可跟踪的标点后缀。设置和会话视图的标点值为 `FUSION_IME_PUNCT_FOLLOW_LANGUAGE`（0）、`FUSION_IME_PUNCT_ALWAYS_HALFWIDTH`（1）、`FUSION_IME_PUNCT_ALWAYS_FULLWIDTH`（2）。ABI 6 的结构体和函数签名保持兼容。 |
| ABI 9 会话联想 | 开启上屏后联想后，通过 `fusion_ime_session_is_predicting` 判断当前页是否为联想。此时 `selected`、`remaining` 为空，沿用 `fusion_ime_session_candidate` 和 `fusion_ime_session_select`，最多九项，候选来源为 `FUSION_IME_SOURCE_AFTER_COMMIT_PREDICTION`，`covered_keys` 为零。数字键选词后会继续联想，空格和导航键由宿主处理。现有会话结构体布局保持兼容。 |
| ABI 10 用户词库 | 用 `fusion_ime_engine_set_memory_file` 指定 UTF-8 路径，空路径关闭文件。用 `fusion_ime_engine_delete_learning` 传引擎、查询结果、候选所在列表、下标和查询按键。用 `fusion_ime_engine_set_incognito` 输入 0 或 1。用 `fusion_ime_engine_export_memory`、`fusion_ime_engine_import_memory` 读写 TSV，或用 `fusion_ime_engine_clear_memory` 清除。依然使用原有结构体布局。 |
| ABI 11 词库结果与状态 | `fusion_ime_engine_import_memory_report` 和 `fusion_ime_engine_export_memory_report` 写出条数与错误。`fusion_ime_engine_memory_status` 读取状态快照，`fusion_ime_engine_retry_memory` 立即重试并写出结果。按键后或宿主定时器里调用 `fusion_ime_session_take_memory_status_changed`，收到 1 时再读取快照。会话视图的 C 结构体沿用原布局。 |
| ABI 13 形码表 | 用 `FUSION_IME_ENABLE_AUXILIARY` 启用辅助码，再按需设置 `FUSION_IME_AUXILIARY_XIAOHE` 选择小鹤形。`fusion_ime_engine_import_aux_report` 接收源和目标路径，调用方通过报告的 `error` 判断导入结果。`fusion_ime_engine_load_aux` 载入已有表，`fusion_ime_engine_aux_source` 返回实际使用的来源。切换方案或换表后可刷新共享会话。 |
| ABI 14 学习同步 | `fusion_ime_engine_set_sync_folder` 接收 UTF-8 路径，空视图关闭同步。`fusion_ime_engine_sync_now` 立即尝试，`fusion_ime_engine_sync_status` 读取状态。返回 `FUSION_IME_OK` 后检查 `last_error`。用 `fusion_ime_engine_delete_sync_file` 暂停发布并移除本机文件。原有结构布局和维护返回值兼容，`fusion_ime_engine_maintain_memory` 的布尔值仍表示是否压缩过本机日志。 |
| ABI 15 翻页键 | `paging_flags` 的三个位分别控制左右方向键、`-` / `=`、`<` / `>`。核心默认开启方向键和 `<` / `>`，ABI 6 至 14 使用同样的默认值。PageUp、PageDown 始终可在组字时翻页。启用 `-` / `=` 后，`=` 翻下一页，`-` 优先翻上一页，第一页仍可作日语长音。网址、邮箱和已有的拼音键用途优先。`fusion_ime_session_paging_direction` 只读查询按键的翻页方向。外壳传入是否还有上一子页，可先处理窗口内部翻页，再将到达子页边界的键交给共享会话。 |
| 上屏后联想 | 用 `fusion_ime_engine_predict` 传入 `fusion_ime_prediction_query`，再用 `fusion_ime_prediction_count` 和 `fusion_ime_prediction_candidate` 读取结果和分数组成。候选视图有效到 `fusion_ime_result_release`。后一个词上屏成功时，用原查询和选择调用 `fusion_ime_engine_record_prediction`。密码框等私密输入将 `private_input` 设为 1。 |
| 版本与错误 | `fusion_ime_version_utf8` 返回库加载期间有效的静态版本字符串。旧的 `fusion_ime_version(void)` 额外提供 NUL 结尾。接口返回固定宽度状态码。ABI 11 词库操作返回 `FUSION_IME_OK` 时，调用方还要检查报告里的操作错误码。Rust panic 在 ABI 边界捕获，状态接口返回 `FUSION_IME_PANIC`，旧版本函数返回空指针。 |

`fusion_ime_memory_issue` 的 `code` 为 `FUSION_IME_MEMORY_*`，`line` 为物理行号（0 表示无行号），`message` 是库加载期间有效的静态英文 UTF-8 视图。外壳可按 `code` 翻译。导入报告的 `first_issue` 可在导入成功时有值，`.error.code` 为 0 才表示完成。导出失败时 `written` 为 0。状态的 `last_error.code` 为 0 时，`unix_milliseconds` 和 `consecutive_failures` 均为 0。

调用方须串行访问同一引擎句柄。每个结果拥有自己的候选数据，即使换词典或销毁引擎也可继续读取。候选字段的指针有效到 `fusion_ime_result_release`，解释字符串的指针有效到 `fusion_ime_string_release`。同一结果可并发读取，释放前须结束所有读取并停止使用借来的视图。句柄由产生它的库配对释放，重复释放或传入其他类型的句柄会返回 `FUSION_IME_INVALID_HANDLE`。

共享会话的调用须与所属引擎的调用串行。会话视图、候选文字和标点后缀由会话持有，可连续读取当前页的候选，下次对该会话调用按键、切换英文模式、点选、清空、刷新或销毁时失效。销毁仍有会话的引擎会返回 `FUSION_IME_INVALID_ARGUMENT`。

字符串用 UTF-8 指针与字节数表示，按长度读取。`{NULL, 0}` 表示空输入或缺省注释。挂载字节块时，描述数组仅需在调用期间有效，数据必须保持只读，直至下次成功挂载或引擎销毁。Swift 外壳应持有 App Group 映射的所有者，确保地址稳定后再传递字节视图。文件页会按访问进入内存，挂载校验会顺序读取映射内容。

### Swift 怎么调用

将 `fusion_ime.h` 加入 Swift target 的桥接头并链接目标平台的 `libfusion_ffi.a`。下面的例子在同一调用内完成查询和上屏回传，`directory` 是包含已编译词典的目录路径。

```swift
enum FusionError: Error {
    case status(fusion_ime_status)
}

func checkFusion(_ status: fusion_ime_status) throws {
    guard status == FUSION_IME_OK else { throw FusionError.status(status) }
}

func withFusionUTF8<T>(
    _ value: String, _ body: (fusion_ime_utf8) throws -> T
) rethrows -> T {
    var value = value
    return try value.withUTF8 { bytes in
        try body(fusion_ime_utf8(data: bytes.baseAddress, len: bytes.count))
    }
}

func commitFirstWholeCandidate(
    directory: String, keys: String, context: String, allowLearning: Bool,
    commit: (String) throws -> Void
) throws {
    var settings = fusion_ime_settings()
    try checkFusion(fusion_ime_settings_default(
        UInt32(MemoryLayout<fusion_ime_settings>.size), &settings))

    var engine: fusion_ime_engine = 0
    try checkFusion(fusion_ime_engine_create(&settings, &engine))
    defer { _ = fusion_ime_engine_destroy(engine) }
    try withFusionUTF8(directory) {
        try checkFusion(fusion_ime_engine_attach_directory(engine, $0))
    }

    try withFusionUTF8(keys) { keyBytes in
        var result: fusion_ime_result = 0
        try withFusionUTF8(context) {
            try checkFusion(fusion_ime_engine_query(
                engine, keyBytes, $0, fusion_ime_utf8(), 9,
                UInt32(FUSION_IME_LANGUAGE_AUTO), &result))
        }
        defer { _ = fusion_ime_result_release(result) }

        let finalList = UInt32(FUSION_IME_LIST_FINAL)
        var count = 0
        try checkFusion(fusion_ime_result_count(result, finalList, &count))
        for index in 0..<count {
            var candidate = fusion_ime_candidate()
            try checkFusion(fusion_ime_result_candidate(result, finalList, index, &candidate))
            if candidate.covered_keys == keyBytes.len {
                let bytes = UnsafeBufferPointer(start: candidate.text.data, count: candidate.text.len)
                try commit(String(decoding: bytes, as: UTF8.self))
                try checkFusion(fusion_ime_engine_record_selection(
                    engine, result, finalList, index, keyBytes, allowLearning ? 1 : 0))
                break
            }
        }
    }
}
```

## 本地自检

- Windows 运行 `powershell -File scripts/check.ps1`。
- macOS 运行 `sh scripts/check.sh`。

两个脚本均加载相应的 `scripts/env` 脚本，把 Cargo 构建产物写入 `FUSION_IME_HOME/target` 或任务副本对应的构建目录，并用 C 编译器编译和运行链接测试。Windows 找不到 `cl.exe` 时会提示并跳过 C 测试。
