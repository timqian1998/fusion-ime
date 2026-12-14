# 融合输入法 Windows 版

适用于 x64 Windows 11，支持 64 位和 32 位程序。正式版按计算机安装，DLL、设置程序与完整词典位于 `%ProgramFiles%\Fusion IME`。两个 DLL 共用一份词典。在 AppContainer 中仍可以输入，学习和日志记录会暂停。

Windows 应用图标来自 `assets/icon/`，修改图标后请重新运行 `python tools/build_icons.py` 再构建。

## 安装与切换

1. 双击 `fusion-ime-<版本>-windows-setup.exe`，在 UAC 提示中确认，再点击「安装」。当前安装包没有代码签名。如果 SmartScreen 显示「Windows 已保护你的电脑」，确认文件来自项目发布渠道后点击「更多信息 → 仍要运行」。
2. 在完成对话框点击「打开语言设置」，进入 **设置 → 时间和语言 → 语言和区域**。进入 **中文（简体，中国）** 的语言选项，在 **键盘** 下用 **添加键盘** 选择 **融合输入法**。如果当前列表没有该语言，先在「语言和区域」中添加。
3. 用 **Win+空格** 切到「融合输入法」。可以在记事本里输入 `zhongguo`、`shiberu` 或 `computer` 查看组字和候选。

完成对话框里的「打开使用指南」会直达融合输入法设置的「使用指南」页。两个入口都使用当前登录用户的普通权限，点击后可以返回对话框继续操作，最后点击「完成」关闭。若入口无法打开，可从开始菜单分别打开「设置」或「融合输入法设置」。

升级时运行新版安装包并点击「升级」。已打开的程序可能继续使用已加载的旧 DLL，重开程序后会使用新版。仍被占用的旧文件将在 Windows 重启时清理。

## 正式版卸载

先切回其他输入法，并在语言选项里移除「融合输入法」键盘。然后打开 **设置 → 应用 → 已安装的应用**，找到发布者为 **Fusion IME** 的「融合输入法」，选择「卸载」。默认保留各账户的用户数据。勾选删除用户数据时，会删除执行卸载的 Windows 账户的设置、学习记录和输入法日志，开发缓存及用户自行选择的同步目录会保留。

## 开发者打包与注册

在 x64 Windows 上准备 MSVC x64/x86 工具链和 Rust 的 `x86_64-pc-windows-msvc`、`i686-pc-windows-msvc` 目标。将同一轮构建的完整词典及归因所需的构建数据放在 `FUSION_IME_HOME`，然后在仓库根目录运行以下命令。

```powershell
. scripts/env.ps1
python tools/package_windows.py
```

输出在 `FUSION_IME_HOME/dist/fusion-ime-<版本>-windows-setup.exe`，版本取自 workspace。脚本会校验词典并生成逐句归因附件。安装包用系统 XPRESS-HUFF 压缩，解包时逐文件核对 SHA-256。默认跳过签名。如已配置代码签名证书，可以传入 `--certificate-thumbprint <指纹>` 和可选的 `--timestamp-url <URL>`，并通过 `FUSION_IME_SIGNTOOL` 指定 `signtool.exe` 路径。

测试可在管理员 PowerShell 中执行以下命令。测试目录须是绝对路径，父目录须存在。`--no-system` 只操作测试路径中的安装文件。

```powershell
$setup = Join-Path $env:FUSION_IME_HOME 'dist/fusion-ime-1.0.0-windows-setup.exe'
$trial = Join-Path $env:CARGO_TARGET_DIR ('setup-trial-' + [Guid]::NewGuid().ToString('N'))
Start-Process -FilePath $setup -ArgumentList "--install-dir `"$trial`" --no-system --silent" -Wait -PassThru
Start-Process -FilePath $setup -ArgumentList "--uninstall --install-dir `"$trial`" --no-system --silent" -Wait -PassThru
```

源码开发仍可从仓库根目录运行以下命令。在管理员窗口中构建和注册 x64 开发版，词典从 `%LOCALAPPDATA%\fusion-ime\dict` 读取。若机器上已安装正式版，脚本会在替换 64 位 COM 路径前显示警告。

```powershell
Start-Process powershell -Verb RunAs -ArgumentList '-NoProfile','-NoExit','-ExecutionPolicy','Bypass','-File',"`"$((Resolve-Path platforms\windows\scripts\register.ps1).Path)`""
```

### 候选窗与按键

候选横排一行，浅色小编号对应数字键。第一项用系统强调色标出，鼠标悬停到其他候选时会高亮。候选窗随 Windows 的浅色、深色、高对比度和显示缩放变化。屏幕边缘空间有限时会收紧间距并用省略号截断长候选，靠近底边时把窗口移到光标上方。

候选窗对齐组字起点，起始宽度约能容纳九个两字候选。同一次组字中按需加宽，临近屏幕右边缘时左移一次。输入暂时查不到候选时，窗口继续显示读音。

- 在任务栏输入法设置菜单里选「候选字号」。小、中、大、特大分别使用系统消息字号的 1、1.5、1.75、2 倍。默认「中」，在 100% 显示缩放下候选字约为 18 像素。读音、编号、假名小字、间距及圆角随同放大。
- 左上角显示读音。全拼和双拼都按空格分音节，例如小鹤双拼的 `rshe` 显示为 `rong he`。首选经过纠错时显示纠正后的读音，例如 `zhognguo` → `zhong guo`。日语罗马字保留原样。
- 候选后面的灰色假名是纯汉字日语词的读音，例如「中野 なかの」。带假名的日语词、普通中文和英文候选没有小字。
- 外来语的小字显示词典提供的原词和来源语言，例如「アルバイト 〔德〕Arbeit」。
- 候选有多页时，右上角显示页码，例如 `‹ 2 ›`。到达第一页或最后一页时，对应的箭头变灰。只有一页时隐藏页码。

| 按键 | 行为 |
| --- | --- |
| 单按 Shift | 在融合和纯英文之间切换。组字时先原样上屏，保留大小写。 |
| 字母 | 开始或继续组字。组字中保留全拼隔音符 `'`、启用辅助码时的全拼引导键 `[`、日语长音键 `-` 及方案占用的键，例如微软双拼的 `;`。 |
| 标点 | 按当前句子的语言输入标点。组字时，非组字键先上屏首选，再把候选计入当前句子。 |
| Ctrl+. | 在「跟着语言」和「总是全角」之间切换，并保存设置。 |
| Backspace / Esc | 删一键。分步选字后撤销最近一次选择，有新打的按键时先删新键。Esc 清空整次组字。 |
| 空格、1–9、鼠标 | 选当前页第一项、相应编号或点击的候选。 |
| Enter | 上屏已选文字和原样余键，保留大小写。 |
| ←、PageUp、`<`、`-` / →、PageDown、`>`、`=` | 组字时翻到上一页或下一页。`<`、`>` 是《》键（Shift+逗号、Shift+句号）。到达页首或页尾时保留当前页和组字，第一页的减号仍可打日语长音，例如 `ko-hi-` → コーヒー。 |
| ↑、↓ | 组字时保留当前页和组字。 |
| Tab | 从自动识别进入中文，再按中文 → 日语 → 英文循环，跳过已关闭或没有候选的语言。切换后回到第一页。只开启中文时，Tab 由当前程序处理。 |

默认左右 Shift 都支持。按下再松开须在 500 毫秒内，期间的其他按键或鼠标点击会取消切换。切换后光标附近会短暂显示「英」或「中」，约 0.8 秒后消失，字号跟随「候选字号」。纯英文状态下按键直接交给程序，字母和标点按当前键盘布局输入，`Ctrl+.` 也交给程序。Caps Lock 开着时，两种状态都让程序直接接收字母。

增删按键后回到第一页，并恢复自动识别。空闲时，方向键、翻页键、保持原样的标点和数字由宿主处理。使用 Ctrl、Alt、Win 组合键或 Shift+Tab、Shift+方向键、Shift+翻页键时，宿主处理这些按键，**Ctrl+.** 用于切换标点模式。若输入框改变或光标移出组字末尾，原型结束当前组字并保留文档中的原字母。密码框和 PIN 输入框的按键直接交给宿主。

默认「跟着语言」，中文、日语句子用全角中文标点，英文句子用半角。数字沿用句子的标点样式。选择「总是全角」时，英文句子也用全角，例如 `hello，`。纯英文直输使用半角标点。`www.`、`http:` 和带 `@` 的地址在组字中保持原样，可用回车上屏。无法读取前文时，按上次上屏的候选语言选标点，引号交替开合。

光标留在刚上屏的标点后，默认在 600 毫秒内再按同一个标点键，会替换成另一种形式。逗号按「，」→「、」→「,」循环，句点、问号等在全角和半角之间切换。例如在中文句子中输入 `3.14` 时，连按句点键把「。」切成 `.`。纯英文直输连按照常插入。要连续插入多个同样的标点，可以等过时间窗口再按，或在「输入」页关闭「连按切换中英文标点」。

选中只覆盖前半段的候选时，已选文字会留在组字区，候选换成余键对应的词。小鹤 `xnhe` 选「小」后显示「小he」，再选「和」就一次上屏「小和」。

Windows 固定关闭上屏后联想，组字时仍可显示中文长词候选。

选过的词会被记住，下次排得更靠前。分步选字选出的整词会记成用户词。学习记录保存在 `%APPDATA%\fusion-ime\memory.log`，所有程序共用：一个程序里学到的词，其他程序在下一次按键时就能用上。候选显示时按 **Ctrl+Shift+1**～**Ctrl+Shift+9** 删除对应候选的学习记录：用户词整条删掉，词典里本来就有的词只清掉学来的加分。打开「无痕模式」后照常按已学的记录排序，但不再学习，也不写文件，语言栏图标右上角会出现一个蓝色小三角。

连着选两个英文词时，第二个词上屏时在组字区内补一个前置空格。标点和中日文候选直接接在英文词后。手动输入的空格会保留。

### 更新开发注册

1. 从任务栏的输入法指示器切到其他输入法（也可以按 **Win+空格**）。
2. 在新版仓库根目录重新运行「开发者打包与注册」中的注册命令。管理员窗口显示 `Registered` 后，重开试用程序并切回「融合输入法」。
3. 在记事本里输入一组候选，打开任务栏中的设置菜单，试切「候选字号」。上屏英文后按逗号，再按 **Ctrl+.** 切换标点模式并试打逗号。

不用关掉所有程序。浏览器、资源管理器等用过输入法的程序会一直占着旧 DLL，Windows 不能覆盖它，注册脚本会把旧文件改名为 `fusion_tsf.old-<时间>.dll` 放在一边，再放入新版。已经开着的程序继续用旧版，重开后用新版；改名的旧文件在下次运行注册脚本时清理。

### 离屏预览候选窗

从仓库根目录运行以下命令。测试使用候选窗的绘制代码生成四档字号在浅色、深色及 100%、150% 缩放下的 16 张 PNG，输出到 `FUSION_IME_HOME/screenshots/t17a/`。

```powershell
. scripts/env.ps1
cargo test --release -p fusion-tsf render_candidate_size_screenshots -- --ignored --nocapture
```

翻页预览使用默认字号和 100% 缩放，生成第一页、中间页、最后一页和只有一页的浅色及深色 PNG，输出到 `FUSION_IME_HOME/screenshots/t17b/`。

```powershell
cargo test --release -p fusion-tsf render_candidate_paging_screenshots -- --ignored --nocapture
```

稳定性预览用完整词典逐键输入 `nihaoshijie`，生成浅色、100% 缩放、中档字号的 11 帧，输出到 `FUSION_IME_HOME/screenshots/t17c/`。

```powershell
cargo test --release -p fusion-tsf render_stable_candidate_screenshots -- --ignored --nocapture
cargo test --release -p fusion-tsf full_dictionary_wjyi_after_chinese_context -- --ignored --nocapture
```

### 从任务栏打开设置

切到「融合输入法」后，在 Windows 11 任务栏找到输入法指示器旁的模式图标。**左键单击**在融合输入和英文直输之间切换，和单按 Shift 一样。**右键单击**打开浮出菜单。经典浮动语言栏的下拉箭头打开同样的常用选项。

在菜单中选择「使用指南…」，可直接查看选字、切换候选语言和翻页等用法。

自动识别时图标显示「自」，文字显示「自动」。图标的字跟着任务栏的深浅色走：浅色任务栏上是黑字，深色任务栏上是白字，切换 Windows 模式后，下次切换焦点或按键时更新。组字时按 **Tab** 强制语言，会显示「中」「日」或「英」。纯英文状态显示「英」，悬停说明为「英文直输」。融合状态的标点设为「总是全角」时，图标右下角会多一个点。

| 菜单项 | 用法 |
| --- | --- |
| 融合输入 / 英文直输 | 选择当前输入模式。 |
| 中文 / 日语 / 英文 | 中文始终开启。日语、英文可以独立切换，切换后菜单仍然打开。 |
| 拼音方案 | 选择全拼、小鹤双拼或微软双拼。「更多方案…」打开设置窗口。 |
| 自动纠错 / 无痕模式 | 点击立即切换，可接着调整其他开关。 |
| 词库 | 导出或导入 UTF-8 TSV，或清除学习记录。无痕模式下三项停用。 |
| 设置… | 打开独立的设置窗口。模糊音、辅助码、候选字号、标点和 Shift 切换选项均在设置窗口。 |
| 关于 | 查看当前版本、词典加载状态和词典目录。 |

用 **↑ / ↓** 移动焦点，用 **Enter / 空格** 操作。用 **→** 进入子菜单、用 **←** 返回。**Esc** 优先关闭子菜单，再关闭浮出菜单。也可点击菜单外或再点一次任务栏图标关闭。学习记录存盘失败时，可在菜单顶部点击「重试」。

菜单和设置窗口共用 `settings.json`，改动立即生效。其他程序在下一次处理输入法按键前加载修改。菜单保存时保留未知字段。

### 设置窗口

从任务栏输入法菜单选择「设置…」。左侧导航有「输入」「候选」「模糊音」「隐私与词库」「使用指南」和「关于」六页。候选字号可以即时预览，辅助码在「输入」页末尾，「关于」显示版本和词典目录，可打开第三方声明、设置文件和日志目录。窗口可调整大小，并跟随 Windows 的深浅色和强调色。

用 Tab / Shift+Tab 移动焦点，空格或 Enter 操作控件，Ctrl+Tab / Ctrl+Shift+Tab 切换页面。方向键可切换导航和候选字号。下拉列表用上下键选项、Enter 确认，Esc 先关闭列表，再关闭窗口。

窗口每次改动都会写入与菜单共用的 `%APPDATA%\fusion-ime\settings.json`，并保留设置文件中的未知字段。已打开的程序会在下一次处理输入法按键前读取修改。从菜单或记事本修改文件后，切回设置窗口即可看到新值。词库导出、导入和清除在任务栏菜单中。

「输入 → 翻页」中的「方向键」「减号、等号」「书名号键」对应 `paging_arrows`、`paging_minus_equal`、`paging_brackets` 三个布尔字段。三组默认开启，旧设置文件缺少字段时也按开启处理。PageUp、PageDown 始终可用。关掉左右方向键翻页后，组字时按它们会保留当前页和组字。关掉《 》键翻页后，组字时按这两个键会先上屏首选，再按当前标点设置输入标点。

注册脚本会把 `fusion-settings.exe` 和输入法 DLL 放在同一目录。开发时可用 `fusion-settings.exe --settings "<临时目录>\settings.json"` 或 `FUSION_IME_SETTINGS_PATH` 指定测试设置，形码表、词典和日志目录也从该临时目录定位。

要生成设置页的深浅色、150% DPI 和两种控件状态的离屏预览，可在仓库根目录运行以下命令。图片保存在 `FUSION_IME_HOME/screenshots/t49/`。

```powershell
. scripts/env.ps1
cargo test --release -p fusion-tsf render_settings_window_screenshots -- --ignored --nocapture
```

## 词典和设置

安装后的 DLL 读取 `%LOCALAPPDATA%\fusion-ime\dict\` 中已有的完整词典。需要重新生成时，从仓库根目录先加载环境脚本，再编译词典。

```powershell
. scripts/env.ps1
cargo run --release -p fusion-cli -- build-dict
```

词典缺失或校验失败时，空格、数字 1 或回车仍可上屏原字母。已启用语言的完整词典使用只读内存映射，活跃实例可在同一进程里共享映射。关闭语言时释放当前实例对相应文件的映射，重新开启时按需载入。更换词典后重新打开试用程序以载入新版本。

也可以手改 `%APPDATA%\fusion-ime\settings.json`，用 UTF-8 保存 JSON。各字段均可省略。默认使用全拼，关闭模糊音和辅助码，候选字号为中，标点跟着语言。手改保存后，在下一次处理输入法按键时生效。

```json
{
  "scheme": "xiaohe",
  "fuzzy": ["z-zh", "an-ang"],
  "aux": true,
  "aux_scheme": "xiaohe",
  "show_shape_codes": true,
  "autocorrect": true,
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
  "paging_brackets": true
}
```

- `scheme` 接受 `quanpin`、`xiaohe`、`weiruan` 或 [双拼方案数据](../../data/shuangpin_schemes.json) 中受核心支持的 ID。
- `fuzzy` 是模糊音组列表。可选组为 `z-zh`、`c-ch`、`s-sh`、`n-l`、`h-f`、`r-l`、`an-ang`、`en-eng`、`in-ing`、`ian-iang`、`uan-uang`、`fa-hua`、`fan-huan`、`fang-huang`、`fei-hui`、`fen-hun`、`feng-hong`、`fo-huo`、`fu-hu`。
- `aux` 控制辅助码开关，`aux_scheme` 可设为 `radical`（默认）或 `xiaohe`。小鹤形码表导入到 `%APPDATA%\fusion-ime\aux_xiaohe.tsv`，启动时加载。文件缺失或无法读取时，菜单会提示暂用部首。全拼下在末尾音节后按 `[` 再输入辅助码，双拼下在末尾完整音节后直接输入辅助码。`show_shape_codes` 控制候选旁是否用灰色小字显示中文单字的形码（默认 `false`），只在辅助码打开时起作用，显示当前生效来源的形码，最多 3 个，用 `/` 隔开。
- `autocorrect` 控制自动纠错。省略该字段时默认开启。
- `japanese` 和 `english` 控制各自的候选。省略时默认开启。关闭英文后，在融合输入模式中英文句子也用中文标点。连按切换可输入半角标点。`english_mode` 单独控制 Shift 切换的英文直输。
- `candidate_size` 接受 `small`、`medium`、`large`、`extra_large`。
- `punctuation` 使用 `follow_language` 或 `always_fullwidth`。省略时使用 `follow_language`，已保存的 `always_fullwidth` 继续生效。旧值 `always_halfwidth` 按 `follow_language` 加载，下次保存时写回当前值。
- 旧设置中的 `predict_after_commit` 会被忽略，下次保存时移除。
- `english_mode` 为 `true` 时启用纯英文，在其他程序下一次处理按键前生效。旧设置缺少此字段时使用融合状态。
- `shift_toggle` 接受 `both`、`left`、`right`、`off`。
- `punctuation_repeat` 控制连按标点切换，`punctuation_repeat_ms` 设置时间窗口，单位为毫秒。

密码框不读取前文，也不学习选词。浏览器无痕窗口和应用标记为隐私输入（`IS_PRIVATE`）的可编辑文本框可以正常组字、选词和上屏，同时关闭前文读取、选词与用户词学习、首次使用提示。读取不到前文时以空字符串查询。普通输入框的学习记录保存在 `%APPDATA%\fusion-ime\memory.log`，所有程序共用，只存在本机。

## 许可证与第三方声明

安装目录包含 GPL-3.0 正文 `LICENSE`、`THIRD_PARTY_NOTICES.md` 和逐句署名附件。在任务栏菜单打开「关于」，选择「是」可在记事本中查看第三方声明。开发注册脚本把两份声明复制到 `%LOCALAPPDATA%\fusion-ime\tsf\`。

分发完整词典时，从加载了 `scripts/env.ps1` 的仓库根目录运行
`python tools/build_notices.py --check --attribution-dir <分发暂存目录>`。
将生成的 `third-party-attribution.zip` 与两份声明文件放在一起。该附件含 Tatoeba
句 ID 和作者，以及中文维基新闻的标题与原页修订 ID。注册脚本会把
`%FUSION_IME_HOME%\notices\third-party-attribution.zip`（用 `--attribution-dir` 生成到这里）一起复制过去，找不到时只给警告。

## 注销开发版与日志

当前 COM 路径指向开发版时，先切回其他输入法，从语言选项中移除「融合输入法」键盘，关闭设置窗口和用过输入法的程序，然后在仓库根目录用管理员 PowerShell 运行以下命令。

```powershell
Start-Process powershell -Verb RunAs -ArgumentList '-NoProfile','-NoExit','-ExecutionPolicy','Bypass','-File',"`"$((Resolve-Path platforms\windows\scripts\unregister.ps1).Path)`""
```

如果卸载时报告 DLL 正在使用，关闭仍加载它的程序，或注销并重新登录后删除 `%LOCALAPPDATA%\fusion-ime\tsf\fusion_tsf.dll`。词典、设置和日志仍在原位置。

日志在 `%LOCALAPPDATA%\fusion-ime\logs\tsf-<进程 ID>.log`，只含操作名和代码。若只看到原字母，检查是否有 `dictionary-open`、`dictionary-format` 或 `dictionary-set`，并确认词典文件来自同一轮构建。设置无效时，已打开的输入法沿用上一次有效设置，首次载入则使用默认值。错误记到以 `settings-` 开头的日志行。若特定程序没有候选窗，先在记事本验证，再记录发生问题的程序和缩放比例。

输入法检测到密码或 PIN 输入范围，或识别出原生密码框，并因此放行按键时，会记录 `input-protected`。同一进程只记一次。

单按 Shift 未切换时，从任务栏输入法菜单选择「打开日志目录」，查看对应进程日志中以 `shift-tap-` 开头的记录。每个原因在进程内只记第一次。`other-held` 后的十六进制数是同时按住的键（例如 `0x000000A2` 是左 Ctrl）。`other-key-down` 表示期间有别的按键，`different-shift` 表示两次 Shift 事件来自不同侧。`unknown-side` 附带扫描码，`disabled-side` 表示该侧未启用。`timeout`、`mouse`、`missing-down` 分别表示超时、鼠标操作打断、松开时缺少按下记录。
