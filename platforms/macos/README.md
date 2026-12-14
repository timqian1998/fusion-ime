# 融合输入法 macOS 原型

适用于 Apple Silicon Mac，最低目标系统为 macOS 13。需要 Xcode 的 Swift 工具链和 Rust。从仓库根目录运行。

## 构建

```sh
. scripts/env.sh
sh platforms/macos/scripts/build.sh
```

App 图标和菜单栏的输入源图标都来自 `assets/icon/`（T50 生成，用户选定的「融字」）。`build.sh` 拷入 `fusion.icns`，并用 `tiffutil` 把 16 px、32 px 两张模板图合成 `fusion-template.tiff`。dmg 的卷图标也用 `fusion.icns`。

主目录的 `FusionIME.app` 在 `$FUSION_IME_HOME/macos/`。位于 `$FUSION_IME_HOME/work/<名字>/` 的副本使用 `$FUSION_IME_HOME/macos-<名字>/`，Swift 构建缓存也在对应目录。默认构建（包括 `scripts/check.sh`）使用临时测试词典自检。这一步可以在 SSH 会话中执行。

加载环境脚本后，可用下方命令制作自带完整词典的 App。

```sh
FUSION_IME_BUNDLE_DICT="$FUSION_IME_HOME/dict" sh platforms/macos/scripts/build.sh
```

脚本对 10 个词典文件做完整 CRC 校验，将它们放进 `Contents/Resources/dict/`，再做 ad-hoc 签名、严格签名校验及包内词典自检。全部通过后才发布到输出目录。对外分发用的 Developer ID 签名和公证见下方「打包发布」。

编译时把用户目录、cargo 目录和仓库目录换成 `/build-home`、`/cargo`、`/workspace`，并去掉调试符号里的源码路径，函数名保留。App 里还有文件含当前用户的目录时，脚本会列出文件并停下。

完整词典的默认目录是 `~/Library/Caches/fusion-ime/dict/`。从仓库根目录运行下方命令可用已有源数据重建。

```sh
. scripts/env.sh
cargo run --release -p fusion-cli -- build-dict
```

运行时依次检查开发目录 `$FUSION_IME_HOME/dict`（仅当进程设置了 `FUSION_IME_HOME`）、App 内的 `Contents/Resources/dict` 和旧版缓存目录 `~/Library/Caches/fusion-ime/dict`，使用第一个通过结构检查的位置。菜单「关于」显示实际加载的来源和路径。

中文词典和已启用语言的词典用只读内存映射打开。关闭日语或英文会释放相应映射，重新开启时按需载入。开发目录中的词典可通过替换文件更新，替换后重启输入法进程。所有位置都加载失败时，仍可以用空格、数字 1 或回车上屏原字母。

## 安装、切换和更新

1. 确认要试用后，从主目录的仓库根目录运行 `sh platforms/macos/scripts/install.sh`。脚本默认校验并打包 `$FUSION_IME_HOME/dict`，将自带完整词典的 App 装到当前用户的 `~/Library/Input Methods/`。词典缺失或校验失败时会中止安装。
2. 打开 **系统设置 → 键盘**，在**文字输入**里点**输入法**旁边的**编辑…**，点击 **＋**，在**简体中文**下添加「融合输入法」。英文界面显示 **Fusion IME**。第一次安装后如果列表里没有它，注销 macOS 并重新登录，再添加。
3. 从菜单栏的输入法菜单切到「融合输入法」。在备忘录、Safari 或终端里输入 `zhongguo`、`nihongo` 或 `tsunami`，确认文档内组字有下划线，候选在光标附近。终端开启「安全键盘输入」时会透传按键。常用按键见菜单里的「使用指南…」。
4. 更新时先切到其他输入法，再运行同一个安装命令，最后切回「融合输入法」。脚本先在临时目录准备新版 App，再整体替换，随后结束旧进程。确认旧进程退出后才清理其 App 副本。系统会重新启动新版进程。如果系统继续使用旧版，注销并重新登录后再试。

### 双击 App 的欢迎窗口

Mac 没有安装程序，所以双击 FusionIME.app 起到 Windows 安装完成页的作用（M28），不会自己弹出：

| App 在哪里 | 双击后 |
| --- | --- |
| 不在「Input Methods」文件夹里，例如还在 dmg、「下载」里 | 只显示欢迎窗口，写明拖进「Input Methods」、注销重新登录、添加输入法三步。不起输入法服务，以免和已经装好的那份抢连接名。欢迎窗口和使用指南都关掉后退出 |
| 在「Input Methods」里，但系统里还没有启用、可选的融合输入法输入模式 | 照常起输入法服务，约半秒后再查一次，仍未添加就显示欢迎窗口，写明怎么添加 |
| 已经添加 | 和以前一样，不显示窗口 |

窗口有三个按钮：
- 「打开键盘设置」：打开「系统设置 → 键盘」。系统没有直接跳到输入法列表的地址，所以窗口里写明接下来点哪里；
- 「打开使用指南」：打开「使用指南」窗口；
- 「好」：关掉窗口。

前两个按钮点了不关窗口。还没装好时没有运行时，使用指南的例子按设置文件里的拼音方案写，只读不写，所以之后第一次切到输入框，仍算新装、照常提示。

已经在用的输入法进程收到双击时，系统只会把它带到前台，这时不显示窗口，要看使用指南请从菜单打开。

M15 起包标识从占位的 `local.fusionime.inputmethod.Fusion` 换成 `io.github.timqian1998.fusionime.inputmethod.Fusion`。从更早的版本更新时，先在输入法列表里移除旧的「融合输入法」，再运行安装命令，注销并重新登录后重新添加。设置、学习记录和日志在 `~/Library/Application Support/fusion-ime/`，与包标识无关，照常沿用。

## 候选与按键

| 按键 | 行为 |
| --- | --- |
| 单按 Shift | 在融合和纯英文之间切换。组字时先原样上屏，保留大小写。 |
| 字母 | 开始或继续组字。全拼隔音符、日语长音、启用的辅助码引导键及当前方案占用的键按共享会话处理。 |
| 空格、1–9、鼠标 | 组字时选当前页第一项、指定编号或点击的候选。联想时用 1–9 或点击选词，空格照常交给宿主。 |
| Ctrl+Shift+1–9 | 删除当前显示页指定编号的组字候选的学习记录，并刷新候选。无痕时保留记录。候选窗未显示时由宿主处理。 |
| 回车、Esc | 组字时回车上屏原样余键并保留已选前缀，Esc 取消这次组字。联想时回车交给宿主，Esc 只收起联想窗。 |
| Delete（退格） | 删一键。分步选字后，可逐步撤销选择。 |
| ←、PageUp、`<`、`-` / →、PageDown、`>`、`=` | 组字时先在显示子页间翻页，到当前会话页的边界再翻到上一会话页的末尾或下一会话页的开头。到候选首尾时保留当前页和组字。`<`、`>` 是《》键（Shift+逗号、Shift+句号）。没有上一页时，减号仍打日语长音，例如 `ko-hi-` → コーヒー。空闲时方向键和 PageUp、PageDown 由宿主处理，字符键照常输入。 |
| ↑、↓ | 组字时保留当前候选页。空闲时由宿主处理。 |
| Tab | 从自动识别进入中文，再按中文 → 日语 → 英文循环，跳过已关闭或无候选的语言。切换后回到第一页，增删键后恢复自动识别。只开启中文时，Tab 由宿主处理。 |
| 标点 | 按当前句子的语言输入标点。组字时，非组字键先上屏当前显示页的首项，再把候选计入当前句子。 |
| Control + . | 在「跟着语言」和「总是全角」之间切换，并保存设置。 |

翻页键分三组，可以在「设置…」窗口的「翻页」里各自关掉（M34），PageUp、PageDown 始终可用。方向键关掉后，组字时按它保留当前页和组字；`-`、`=` 关掉后，减号只打日语长音，等号按普通标点处理；`<`、`>` 关掉后，先上屏当前显示页的首项，再打出《》。

默认左右 Shift 都支持，和 Mac 上其他中文输入法一样：按下再松开须在 500 毫秒内，期间按了别的键（包括另一个 Shift 或 Command 等修饰键）、点了鼠标或换了输入框就不切换。有些宿主会把同一次 Shift 的按下、松开各送两次，第二份会被忽略（M13）。排查时可以运行 `log stream --level debug --predicate 'subsystem == "io.github.timqian1998.fusionime" AND category == "shift"'`，看每次 Shift 是左还是右、按下还是松开、有没有切换。日志只在调试级别输出，不落盘，也不含输入内容。切换后光标附近显示「英」或「中」约 0.8 秒，字号跟随「候选字号」。纯英文模式下，字母、标点及 Control + . 都直接交给宿主。Caps Lock 开着时，两种模式都让宿主直接接收字母。

标点默认「跟着语言」。中文、日语句子用全角中文标点，英文句子用半角。例如「我用 iPhone」后按逗号出「，」，`I love 寿司` 后出 `,`。数字沿用句子的标点样式。选「总是全角」时，英文句子也用全角，例如 `hello，`。纯英文模式使用半角标点。

光标留在刚上屏的标点后时，默认在 600 毫秒内再按同一个键会切换标点。逗号在「，」「、」「,」之间循环，例如 `你好，` → `你好、` → `你好,` → `你好，`。「跟着语言」时英文句子从半角开始，`like,` → `like，` → `like、` → `like,`。其他键在全角和半角之间切换，例如连按句点键把 `3。` 改成 `3.`。移动光标、切换输入框或点击鼠标会结束这次连按。按住键触发的系统自动重复照常插入。在「设置…」窗口的「标点」一行可以关闭连按切换，纯英文模式下连按照常插入。宿主明确拒绝替换时，输入法会在当前光标处直接插入。

候选窗横排，灰色假名标注纯汉字日语候选，外来语附词典提供的原词和来源语言。多页时右上角显示页码，按 Tab 后还会显示当前筛选语言。窗口跟随系统浅色和深色，在同一次组字中按需加宽，靠近屏幕底边时可显示在输入位置上方。

拼音行过长时，省略号显示在开头，末尾保留最近输入的部分。组字达到 128 键时，候选上方显示「已到长度上限，请先选字」，已分步选中的原始键也计入上限。满了以后再按组字键会被输入法收下，组字区和文档都保持原样。删掉一键、完成上屏或取消组字后，提示消失。

macOS 没有上屏后联想（M23，用户：「去掉，手机保留」）：候选上屏后不显示联想，空闲时数字键与空格直接交给宿主。组字时的长词联想照常。

英文接英文时，需要的空格随第二个词上屏。切走输入法、换输入框或宿主要求结束组字时，保留原字母。宿主已经移除组字区时，输入法清空会话。系统报告安全输入时，直接把按键交给宿主并暂停学习。

## 设置与日志

切到「融合输入法」后，点菜单栏输入法图标。设置立即生效，手动保存的 JSON 会在下一次按键或打开菜单时读取。

菜单里只有顶层项，没有子菜单：macOS 26 上，在输入法菜单的子菜单里点任何一项，系统交给输入法的都是该子菜单的第一项（M13）。多选一的设置都放在「设置…」窗口里。

| 菜单项 | 用法 |
| --- | --- |
| 切换为纯英文 / 切换为融合 | 显示当前模式，点击切换。 |
| 全拼 / 小鹤双拼 / 微软双拼 | 单选拼音方案。在设置窗口里选了其他双拼时，当前方案也列在这里并打勾。 |
| 自动纠错 | 默认开启，支持全拼和英文，当前组字立即刷新。 |
| 设置… | 打开「融合输入法设置」窗口，见下表。 |
| 使用指南… | 打开「融合输入法使用指南」窗口（M27），按场景列出常用按键：打字和选词、Tab 切换语言、翻页、标点、分步选字、日语、学习和其他。例子按当前拼音方案写，全拼、小鹤、微软双拼以外的方案用全拼的例子。M30 起和 Windows 同样排版：按键画成键帽，每组一张卡片，左栏「怎么按」、右栏「会怎样」，补充说明和脚注用灰色小字，例子放在「试一试」块里；窗口拉窄时上下排，「增强对比度」或「降低透明度」打开时键帽只画边框。设置窗口左下角也有同名按钮。 |
| 无痕模式 | 勾选后立即暂停学习，已学记录仍参与排序。候选窗显示「无痕」，切换时光标旁短暂提示「无痕」或「记忆」。开启时导入、导出和清除学习记录置灰。 |
| 导出词库… | 选择 UTF-8 TSV 的保存位置，默认文件名为 `fusion-ime-年-月-日.tsv`。完成后显示导出条数，失败时说明原因。 |
| 导入词库… | 选择融合输入法导出的 TSV，与当前词库合并。完成后显示新增、合并、跳过的条数，并注明首处异常的行号和原因。 |
| 清除学习记录… | 确认后清除本机的选词记录和用户词。 |
| 学习记录没能保存：〈原因〉 / 重试 | 存盘出错时显示原因。恢复文件或目录的访问后，可点「重试」立即补写。 |
| 打开设置文件 / 打开日志文件夹 / 关于 | 打开本地文件或目录，或查看引擎版本和词典状态。 |

设置窗口里每一项改了马上生效并存盘，点「完成」或关掉窗口后回到原来的程序。窗口浮在其他窗口上面，切到别的程序时也不会自动隐藏：macOS 26 从输入法菜单打开窗口时，常常不让输入法切到前台，普通窗口会被挡在后面（M13）。

| 设置项 | 用法 |
| --- | --- |
| 拼音方案 | 全拼和全部受支持的双拼。 |
| 候选字号 | 小、中、大、特大。 |
| 辅助码 | 「关」「部首（内置）」或「小鹤形」。勾选「显示形码」后，当前组字的中文单字候选旁立即出现灰色形码；辅助码关闭时该项置灰并保留勾选状态。用「导入小鹤形码表…」选择本机文件，导入后显示格式、单字数和跳过原因。 |
| 标点 | 「跟着语言」（默认）或「总是全角」，另可勾选「连按切换中英文标点」。 |
| Shift 切换中英文 | 「左右都可以」「只用左 Shift」「只用右 Shift」或「关闭」。 |
| 翻页 | 「方向键 ← →」「减号、等号 - =」「书名号键《 》」三个开关，默认全开。 |
| 语言 | 中文固定开启。日语和英文默认开启，可分别取消勾选。 |
| 输入 | 自动纠错，和菜单里的同名项是同一个设置。 |
| 模糊音 | 逐组勾选，也可以全开或全关。 |

从菜单可直接打开 `~/Library/Application Support/fusion-ime/settings.json`。默认全拼、模糊音和辅助码关闭、字号中、标点跟着语言。下面的配置启用了小鹤双拼和两组模糊音。

```json
{
  "scheme": "xiaohe",
  "fuzzy": ["en-eng", "in-ing"],
  "aux": false,
  "aux_scheme": "radical",
  "show_shape_codes": false,
  "autocorrect": true,
  "incognito": false,
  "japanese": true,
  "english": true,
  "candidate_size": "medium",
  "punctuation": "follow_language",
  "english_mode": false,
  "shift_toggle": "both",
  "punctuation_repeat": true,
  "punctuation_repeat_ms": 600,
  "paging_arrows": true,
  "paging_minus_equal": true,
  "paging_brackets": true,
  "defaults_version": 1
}
```

- `scheme` 接受 `quanpin`、`xiaohe`、`weiruan` 或核心支持的其他[双拼方案 ID](../../data/shuangpin_schemes.json)。
- `fuzzy` 是模糊音组列表，选项与 Windows 版一致。
- `aux` 控制辅助码开关，`aux_scheme` 可设为 `radical`（默认）或 `xiaohe`。旧设置只写了 `aux: true` 时使用部首。全拼下在末尾音节后按 `[` 再输入 1～2 码，双拼下在末尾完整音节后直接输入。匹配的单字排在前面，由用户选字上屏。
- `show_shape_codes` 是布尔值，默认 `false`，与 Windows 同名。它在 `aux` 为 `true` 时生效。每个中文单字最多显示 3 个完整形码，以 `/` 分隔，输入部分辅助码后仍显示完整形码。切换来源或成功导入码表后，下一次刷新使用生效的形码来源。
- `autocorrect` 控制自动纠错，`japanese` 和 `english` 分别控制日语和英文的候选、联想及词典。三项默认开启。关闭英文后，在融合输入模式中英文句子也用中文标点。
- macOS 不读 `predict_after_commit`：旧文件里是 `true` 也按关闭处理，下次保存写成 `false`。iOS 共用这个字段，默认开启。
- `incognito` 默认 `false`，字段名和 Windows 版相同。设为 `true` 时暂停学习，导出、导入和清除菜单置灰。
- `candidate_size` 接受 `small`、`medium`、`large`、`extra_large`，`punctuation` 接受 `follow_language`（默认，文件里没有这个字段时也是）、`always_fullwidth`。旧版本的 `always_halfwidth` 按 `follow_language` 读取，下次保存写成新值。
- `defaults_version` 记录文件是按哪一版默认值保存的，现在是 `1`，每次保存都写，iOS 共用。保存时会写出全部字段，所以没有它的旧文件里，`always_fullwidth` 多半只是当时的默认值，读取时按 `follow_language` 处理；读取不改写文件。手写设置文件，或者从 Windows 拷来设置文件时，要用 `always_fullwidth` 就得同时写上 `"defaults_version": 1`。
- `english_mode` 默认 `false`。Shift 和菜单切换会保存此字段，`true` 时启用纯英文直输。
- `shift_toggle` 接受 `both`、`left`、`right`、`off`，默认 `both`。
- `punctuation_repeat` 默认 `true`，`punctuation_repeat_ms` 的默认窗口为 600 毫秒。
- `paging_arrows`、`paging_minus_equal`、`paging_brackets` 对应「翻页」里的三个开关，名字和 Windows 版相同。默认都是 `true`，旧文件没有这些字段时也按开启处理。
- `guide_hint_shown` 只有 macOS 用，不在 iOS 共用的设置里。刚装好、第一次在输入框里切到融合输入法时，光标旁提示一次「组字时按 Tab 切换中日英 · 菜单里有使用指南」，6 秒后或按任意键消失，随后写入 `true`。判断方法：
  - 还没有设置文件的是新装，提示；
  - 有设置文件但没有这个字段的，是从 1.0.0 升级的老用户，不提示；
  - 改成 `false` 可以再看一次，不用重启输入法，下次切到输入框时就会出现；
  - 密码框里和无痕模式下不提示，等下次切到输入框时再提示。

各字段均可省略。写回时保留未知字段。设置无效时沿用最近一次有效设置，首次启动则使用默认值。

从「打开日志文件夹」可进入 `~/Library/Logs/fusion-ime/`。日志只写错误类型。如果候选只剩原字母，检查 `dictionary-open`、`dictionary-format` 或 `dictionary-set`，并确认对应目录的词典来自同一轮构建。

## 导入小鹤形码表

小鹤形码表由用户从小鹤官网自行下载。在「设置…」窗口的「辅助码」一行点「导入小鹤形码表…」并选择文件。支持两列形码表、小鹤音形表和 Rime 码表，按内容识别格式，可用 UTF-8、带 BOM 的 UTF-16 或 GB18030。有效单字须达到 2,000 个，音形表的单字读音吻合率须达到 90%。验证失败会保留原来的表。无痕模式下也可导入。

导入成功后，当前选择的方案继续生效。要使用新表，在「辅助码」里选择「小鹤形」。导入结果保存在 `~/Library/Application Support/fusion-ime/aux_xiaohe.tsv`，启动时加载。文件缺失或无法读取时，设置窗口会显示「小鹤形（未导入，暂用部首）」。读取失败记到 `auxiliary-load` 日志。

## 用户词库

选词记忆和用户词保存在 `~/Library/Application Support/fusion-ime/memory.log`，与 `settings.json` 同目录，供本机输入法进程和各应用共用。Windows 版同样使用 `memory.log`，并支持通过 TSV 交换词库。启动进程时可用 `FUSION_IME_SUPPORT_DIR` 将设置、学习记录和导入的形码表一起指向另一个目录。

`Ctrl+Shift+1` 至 `Ctrl+Shift+9` 使用当前显示页上的编号。删除用户词会移除该条目。基础词清除学习加分后仍可通过基础词典找到。

词库读写出错时，仍可打字和选词。候选窗显示红色「未保存」，首次出错时光标旁短暂提示「学习记录未保存」。故障期间的新学习暂存在内存中。约一秒后继续操作会触发引擎重试，也可以从菜单手动「重试」。恢复后引擎补写暂存记录，菜单说明和候选窗标记随即消失。启动时若无法读取词库，会记录 `memory-file`，并交由引擎按原路径重试。

和 Windows 一样，追加日志达到 256 KiB 时可在两次编辑之间整理成快照。Mac 在有过编辑后约每秒检查一次，空闲满一秒便检查是否需要整理，并停下定时器，直到下次编辑。输入框失焦、输入控制器停用和进程正常退出前也会检查。无痕时跳过整理。整理调用失败会记入 `memory-maintenance` 日志，存盘状态沿用候选窗和菜单的提示。

## 打包发布

`release.sh` 把自带完整词典的 App 用 Developer ID Application 证书重新签名，开启强化运行时并加时间戳，再做成 `.dmg`。dmg 里有 App、指向 `/Library/Input Methods` 的替身、`安装说明.txt`、`LICENSE`、`THIRD_PARTY_NOTICES.md` 和 `third-party-attribution.zip`。后三个文件也会拷进 App 的 `Contents/Resources/`。

签名身份默认取钥匙串里唯一的 Developer ID Application 证书，可以用 `FUSION_IME_SIGN_IDENTITY` 指定。公证用钥匙串里的 notarytool 配置，默认名叫 `fusion-ime-notary`，可以用 `FUSION_IME_NOTARY_PROFILE` 换名。配置只需存一次，由开发者自己在终端运行下方命令。它会提示输入在 [account.apple.com](https://account.apple.com) 生成的 App 专用密码，脚本不经手密码。

```sh
xcrun notarytool store-credentials fusion-ime-notary --apple-id <Apple ID> --team-id <Team ID>
```

先用 `--local` 在本机试签名。这一步只签名、不公证，文件名带 `-local`：

```sh
sh platforms/macos/scripts/release.sh --local
```

对外分发时去掉 `--local`：

```sh
sh platforms/macos/scripts/release.sh
```

脚本会依次做这些事：

1. 签名后校验强化运行时标志、`codesign --verify --strict --deep`，再跑一次包内词典自检。
2. 公证 App 并装订票据。
3. 签名 dmg，再公证、装订。
4. 用 `stapler validate`、`spctl` 校验。公证失败时打印 Apple 返回的日志。

结果是 `$FUSION_IME_HOME/release/FusionIME-<版本>.dmg` 和同名 `.sha256`。对外分发前有两项要求，缺一项脚本就拒绝运行：

- 仓库根目录要有 `LICENSE` 和 `THIRD_PARTY_NOTICES.md`（T47 生成）。
- 要有声明里链接的逐句署名附件，默认位置是 `$FUSION_IME_HOME/notices/third-party-attribution.zip`，可以用 `FUSION_IME_ATTRIBUTION_ZIP` 指定。附件在 Windows 上由 `tools/build_notices.py` 生成，要用的构建元数据不在仓库里，Mac 上没法重新生成，只能拷过来用。脚本会逐个核对附件里文件的 SHA-256，必须和 `THIRD_PARTY_NOTICES.md` 里列的一致。
- `platforms/macos`、`engine`、`data` 下的改动都已提交。

版本号三个平台共用，只在根 `Cargo.toml` 的 `[workspace.package] version` 里改，`build.sh` 打包时写进 App；`bundle/Info.plist` 里的 `0.0.0` 是占位。每次发布前在 `bundle/Info.plist` 里调高 `CFBundleVersion`。

用 dmg 安装的 App 在 `/Library/Input Methods/`，所有用户可用；`install.sh` 装的在 `~/Library/Input Methods/`。两处包标识相同，不要同时留着：换装前先删掉另一份。

## 卸载

先切换到其他输入法，并在系统设置的输入法列表中移除「融合输入法」，再从仓库根目录运行下方命令。

```sh
sh platforms/macos/scripts/uninstall.sh
```

脚本移除用户已安装的 App 并结束该 App 的进程。词典、设置和日志可继续用于下次安装。

用 dmg 装在 `/Library/Input Methods/` 的版本，先从输入法列表移除，在访达里把 `FusionIME.app` 移到废纸篓，再注销并重新登录。

## 未安装时验证

```sh
sh scripts/check.sh
. scripts/env.sh
output=$(sh platforms/macos/scripts/output-dir.sh)
ime="$output/FusionIME.app/Contents/MacOS/fusion-imk"
"$ime" --self-test "$FUSION_IME_HOME/dict"
"$ime" --self-test "$FUSION_IME_HOME/dict" --benchmark
"$ime" --screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m02"
"$ime" --mode-hint-screenshots "$FUSION_IME_HOME/screenshots/m04"
"$ime" --prediction-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m05"
"$ime" --memory-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m06"
"$ime" --memory-status-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m07"
"$ime" --composition-limit-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m08"
bin=$(swift build --disable-sandbox --package-path platforms/macos --scratch-path "$output/swift" --arch arm64 -c release --show-bin-path)
"$bin/fusion-imk" --auxiliary-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m09"
"$bin/fusion-imk" --shape-code-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m10"
"$bin/fusion-imk" --settings-screenshots "$FUSION_IME_HOME/dict" "$FUSION_IME_HOME/screenshots/m13"
```

自检回放全拼 `zhongguo`、`nihongo`、`tsunami` 和小鹤 `xnhe`，并验证关闭日语、纯英文透传和拆页后的标点选字。上屏后联想自检用 `women` 加空格上屏「我们」，验证开关和数字键选词。长度上限自检验证超出的按键被接收、退格后恢复。词库自检用临时目录验证「小和」的选词学习、重载、删除、无痕、混合 TSV 的导入报告、只读目录恢复后的补写和到期日志整理。小鹤形自检用临时目录生成并导入样本，验证 `xnqz` 将「笑」提到第一，以及删表后重启回退部首。`--benchmark` 还会测量形码按键及按键后读取词库状态变动标志的开销。辅助码截图从 SwiftPM 可执行文件生成，用临时目录中的样本离屏绘制设置窗口和导入提示框。

显示形码自检用全拼 `wo` 和小鹤双拼 `ui` 验证部首注释、临时样本表注释和关闭后的空注释。`--benchmark` 会测量形码显示开关两种状态下的单键耗时。M10 截图用临时设置和样本表离屏绘制浅色、深色候选窗与三种状态的设置窗口。M13 截图用临时设置离屏绘制浅色、深色的输入法菜单和设置窗口，并检查菜单里没有子菜单。设置窗口检查 `FusionIME.app/Contents/MacOS/fusion-imk --settings-window-check "$FUSION_IME_HOME/dict"` 用临时设置照菜单的方式打开真实的设置窗口，约 1.5 秒后检查它确实显示在屏幕上，再关掉；会在屏幕上闪一下窗口，所以不在 `check.sh` 里。

构建自带词典的 App 后，可以直接检查签名和默认的包内词典加载路径。自检使用临时设置和学习记录。

```sh
/usr/bin/codesign --verify --strict "$output/FusionIME.app"
env -u FUSION_IME_HOME "$ime" --self-test-bundled
```
