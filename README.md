<p align="center">
  <img src="website/images/icon.svg" width="96" height="96" alt="融合输入法图标">
</p>

<h1 align="center">融合输入法 Fusion IME</h1>

<p align="center">一个输入法，同时打中文、日语和英文，不用来回切换。</p>

<p align="center">
  <a href="#交给-ai-助手安装">交给 AI 助手安装</a> ·
  <a href="#平台和状态">平台和状态</a> ·
  <a href="#从源码构建">从源码构建</a> ·
  <a href="#许可证">许可证</a> ·
  <a href="PRIVACY.md">隐私</a> ·
  <a href="CONTRIBUTING.md">参与贡献</a>
</p>

> **English:** Fusion IME is an offline input method that lets you type Chinese, Japanese and English in one mode, with no switching. It detects the language as you type and always keeps Chinese first. You can type a Japanese verb from the Chinese reading of its kanji plus romaji okurigana. Quanpin and 18 shuangpin layouts are supported, with Xiaohe and Microsoft as first-class. Licensed under GPL-3.0-only.
>
> **日本語：** 中国語・日本語・英語を切り替えずに入力できるオフライン IME です。漢字を中国語の読みで、送り仮名をローマ字で打つと日本語の動詞になります。

## 交给 AI 助手安装

点开下面的 prompt，用右上角的按钮复制，粘贴给 Claude Code、Codex 等能在你电脑上执行命令的 AI 助手，它会下载、校验并安装。管理员确认、系统安全提示这类事，它会停下来让你自己点。

<details>
<summary>中文 prompt</summary>

```text
请帮我安装「融合输入法」（Fusion IME，开源的中文、日语、英文混打输入法，项目主页 https://github.com/timqian1998/fusion-ime ）。按下面的步骤做，每一步先告诉我你要做什么。

安全规则，必须遵守：
- 不关闭、不绕过杀毒软件、Windows SmartScreen、macOS Gatekeeper 等安全防护，不改系统安全设置，不删除文件的隔离标记。
- 管理员确认（UAC）、输入密码、登录、付款和系统弹出的确认框，都停下来请我自己操作。
- 只从下面写的地址下载。校验不通过就删掉文件、停下来告诉我，不要运行。
- 不读取、不上传我的学习记录和设置（Windows：%APPDATA%\fusion-ime\；macOS：~/Library/Application Support/fusion-ime/）。

1. 判断我的系统。目前支持 64 位 Windows 10 / 11，以及 Apple 芯片、macOS 13 或更新的 Mac。其他系统（Intel Mac、ARM 版 Windows、Linux、安卓）告诉我暂不支持，然后停止。
   如果我要装在 iPhone 或 iPad 上：这只能我自己在设备上操作，你不用下载任何文件。告诉我在 App Store 打开 https://apps.apple.com/app/id6845374281 安装（需要 iOS / iPadOS 17 或更新；中国大陆的 App Store 暂未上架），装好后在「设置 → 通用 → 键盘 → 键盘 → 添加新键盘」里添加「融合输入法」，打字时点地球键切换，不需要打开「允许完全访问」。然后停止。

2. 打开 https://github.com/timqian1998/fusion-ime/releases/latest ，下载最新版本的安装文件和同一页的校验文件 SHA256SUMS.txt，放进「下载」文件夹：
   - Windows：fusion-ime-<版本>-windows-setup.exe（约 157 MB）
   - macOS：FusionIME-<版本>.dmg
   在中国大陆从 GitHub 下载很慢或失败时，这两个文件都可以改从镜像下载：把下载地址里的 https://github.com/timqian1998/fusion-ime/ 换成 https://dl.fusionime.com/，例如 https://dl.fusionime.com/releases/download/v<版本>/<文件名>。镜像的文件和 GitHub 上的相同。
   用 SHA256SUMS.txt 核对 SHA-256（Windows 用 Get-FileHash，macOS 用 shasum -a 256）。页面上没有校验文件，或者对不上，就停下来告诉我。

3. Windows：
   a. 运行前先告诉我：安装包还没有代码签名，Windows 可能显示「Windows 已保护你的电脑」。文件已经核对过，要继续的话由我点「更多信息 → 仍要运行」，之后的管理员确认也由我点。
   b. 运行安装包，等我在安装界面点「安装」并装完。
   c. 检查「设置 → 时间和语言 → 语言和区域 → 中文（简体，中国）→ 语言选项 → 键盘」里有没有「融合输入法」。没有就告诉我怎么用「添加键盘」加上，由我自己点。
   d. 请我按 Win + 空格切到融合输入法，在记事本里用全拼打 zhongwen，第一个候选应该是「中文」。

4. macOS：
   a. 挂载 dmg，先看 ~/Library/Input Methods/ 和 /Library/Input Methods/ 里有没有旧的 FusionIME.app：
      - 都没有：把 dmg 里的 FusionIME.app 拷到 ~/Library/Input Methods/（只装给当前用户，不需要管理员密码）。
      - 只有 ~/Library/Input Methods/ 里有（从旧版升级）：告诉我旧版的版本号（它 Info.plist 里的 CFBundleShortVersionString）。删掉旧的 FusionIME.app，把新的拷进去，再结束正在运行的旧输入法进程 fusion-imk（pkill -f "$HOME/Library/Input Methods/FusionIME.app/Contents/MacOS/fusion-imk"）。系统下次用到时会自动启动新版。
      - 只有 /Library/Input Methods/ 里有：不要再装第二份，也不要改动它（那里要管理员密码）。告诉我可以自己打开 dmg，把 FusionIME.app 拖到 dmg 里的「Input Methods」文件夹替换旧版，按提示输入管理员密码，再注销并重新登录。
      - 两个位置都有：两份会冲突。不要动 /Library/Input Methods/ 里的那份。告诉我这个情况，请我自己在访达里删掉其中一份（删 /Library 里的那份要管理员密码），然后按上面对应的情况继续。
      学过的词和设置在 ~/Library/Application Support/fusion-ime/，不在 FusionIME.app 里，升级后会保留，不要读取、移动或删除。做完推出 dmg。
   b. 请我打开「系统设置 → 键盘 → 文字输入 → 输入法」的「编辑…」，点「＋」，在「简体中文」下添加「融合输入法」。列表里没有的话，请我注销并重新登录后再加。
   c. 请我从菜单栏切到融合输入法，在备忘录里用全拼打 zhongwen，第一个候选应该是「中文」。从旧版升级的，再请我打开输入法菜单里的「关于」，确认版本号是新的；如果还是旧版本，或者输入法菜单里找不到融合输入法，请我注销并重新登录。

5. 装好后告诉我：设置在哪里打开（Windows：开始菜单里的「融合输入法设置」；macOS：菜单栏输入法菜单里的「设置…」），以及怎么卸载（Windows：设置 → 应用 → 已安装的应用；macOS：先从输入法列表里移除，再删掉 ~/Library/Input Methods/FusionIME.app）。

如果我想从源码构建，不要直接开始：先告诉我要装 Rust、Python 3.12 和编译工具，还要下载几 GB 的公开数据、耗时较长，步骤见项目 README 的「从源码构建」一节，等我同意再做。
```

</details>

<details>
<summary>English prompt</summary>

```text
Please install Fusion IME for me (an open-source input method for typing Chinese, Japanese and English together; project page https://github.com/timqian1998/fusion-ime ). Follow these steps and tell me what you are about to do before each one.

Safety rules you must follow:
- Do not disable or bypass antivirus, Windows SmartScreen, macOS Gatekeeper or any other protection. Do not change security settings or remove quarantine attributes.
- Stop and let me do it myself whenever an administrator confirmation (UAC), a password, a sign-in, a payment or a system prompt comes up.
- Download only from the address below. If a checksum does not match, delete the file, stop and tell me. Do not run it.
- Do not read or upload my learned words or settings (Windows: %APPDATA%\fusion-ime\; macOS: ~/Library/Application Support/fusion-ime/).

1. Check my system. Supported today: 64-bit Windows 10 or 11, and Macs with Apple silicon on macOS 13 or later. On anything else (Intel Mac, Windows on ARM, Linux, Android) tell me it is not supported yet and stop.
   If I want it on an iPhone or iPad: only I can do that on the device, and you do not need to download anything. Tell me to install it from the App Store at https://apps.apple.com/app/id6845374281 (iOS / iPadOS 17 or later; not yet on the App Store in mainland China), then add it under Settings → General → Keyboard → Keyboards → Add New Keyboard → Fusion IME, and tap the globe key to switch while typing. It does not need "Allow Full Access". Then stop.

2. Open https://github.com/timqian1998/fusion-ime/releases/latest and download the latest installer plus the checksum file SHA256SUMS.txt from the same page into my Downloads folder:
   - Windows: fusion-ime-<version>-windows-setup.exe (about 157 MB)
   - macOS: FusionIME-<version>.dmg
   If downloading from GitHub is slow or fails in mainland China, download both files from the mirror instead: replace https://github.com/timqian1998/fusion-ime/ in the download URL with https://dl.fusionime.com/, for example https://dl.fusionime.com/releases/download/v<version>/<file name>. The mirror serves the same files as GitHub.
   Verify the SHA-256 against SHA256SUMS.txt (Get-FileHash on Windows, shasum -a 256 on macOS). If the page has no checksum file or it does not match, stop and tell me.

3. Windows:
   a. Before running it, tell me: the installer is not code-signed yet, so Windows may show "Windows protected your PC". The file has been verified; if I want to continue, I will choose More info → Run anyway myself, and I will also answer the administrator prompt.
   b. Run the installer and wait for me to click Install and finish.
   c. Check that "融合输入法" (Fusion IME) appears under Settings → Time & language → Language & region → Chinese (Simplified, China) → Language options → Keyboards. If not, tell me how to add it with "Add a keyboard"; I will click it myself.
   d. Ask me to switch to it with Win + Space and type zhongwen in full pinyin in Notepad. The first candidate should be 中文.

4. macOS:
   a. Mount the dmg, then check ~/Library/Input Methods/ and /Library/Input Methods/ for an existing FusionIME.app:
      - Neither has one: copy FusionIME.app from the dmg to ~/Library/Input Methods/ (current user only, no administrator password needed).
      - Only ~/Library/Input Methods/ has one (an upgrade): tell me its version (CFBundleShortVersionString in its Info.plist). Delete the old FusionIME.app, copy the new one in, then end the old input method process fusion-imk (pkill -f "$HOME/Library/Input Methods/FusionIME.app/Contents/MacOS/fusion-imk"). macOS starts the new version the next time it is needed.
      - Only /Library/Input Methods/ has one: do not install a second copy and do not change that one (it needs an administrator password). Tell me I can open the dmg myself, drag FusionIME.app onto the "Input Methods" folder in it to replace the old copy, enter an administrator password when asked, then log out and back in.
      - Both have one: two copies conflict. Do not touch the one in /Library/Input Methods/. Tell me, ask me to delete one of them myself in Finder (deleting the /Library one needs an administrator password), then continue with the matching case above.
      My learned words and settings are in ~/Library/Application Support/fusion-ime/, not inside FusionIME.app, and they survive the upgrade. Do not read, move or delete them. Eject the dmg when done.
   b. Ask me to open System Settings → Keyboard → Text Input → Input Sources → Edit, click +, and add 融合输入法 (Fusion IME) under Chinese, Simplified. If it is not listed, ask me to log out and back in, then add it.
   c. Ask me to switch to it from the menu bar and type zhongwen in full pinyin in Notes. The first candidate should be 中文. After an upgrade, also ask me to open About in the input menu and check that the version is the new one; if it still shows the old version, or Fusion IME is missing from the input menu, ask me to log out and back in.

5. When done, tell me where the settings are (Windows: "融合输入法设置" in the Start menu; macOS: Settings… in the menu-bar input menu) and how to uninstall (Windows: Settings → Apps → Installed apps; macOS: remove it from the input sources list, then delete ~/Library/Input Methods/FusionIME.app).

If I ask to build from source, do not start right away: first tell me it needs Rust, Python 3.12 and a compiler toolchain, plus a download of several GB of public data and a long build, as described in the "从源码构建" (build from source) section of the README, and wait for my approval.
```

</details>

安装方式有变化（下载镜像、代码签名、新平台）时，这两段 prompt 要一起改。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="website/images/candidates-xiaoku-dark.png">
    <img src="website/images/candidates-xiaoku-light.png" width="762" alt="全拼打 xiaoku：候选依次是中文「笑哭」、日语「咲く（さく）」、中文「小」、日语「効く（きく）」等">
  </picture>
  <br>
  <sub>全拼打 <code>xiaoku</code>：中文「笑哭」排第一；用中文读音 xiao 加罗马字 ku 打出的日语「咲く」「効く」也在同一页。（Windows）</sub>
</p>

## 特点

- **三语混打，自动识别。** 根据正在打的内容判断语言，优先给出这种语言的候选。始终以中文为主：有歧义时，中文排在前面。
- **用中文读音打日语。** 汉字按中文拼音打，送假名按罗马字打，就能得到日语词。不会读的汉字也打得出来，例如 `chengri` →「承り」，小鹤双拼 `pcru` →「抛る」。纯汉字的日语词旁边用小字注出假名读音。
- **英文和外来语互通。** 打 `computer` 能出「コンピューター」，打 `arubaito` 能出「アルバイト」，并注出原词「〔德〕Arbeit」。
- **全拼和双拼。** 支持全拼和 18 种双拼方案，重点保证小鹤双拼、微软双拼。支持模糊音、自动纠错和分步选字；iOS 键盘另有上屏后联想。
- **辅助码。** 可选内置的开源部首辅助码，也可以导入自己的小鹤形码表。
- **标点跟着整句话的语言走。** 中文、日语句子用全角，英文句子用半角。连按逗号键可在「，」「、」「,」之间切换，连按其他标点可切换全角和半角。设置里可以改成「总是全角」，按 `Ctrl + .`（Mac 上是 `Control + .`）随时切换。
- **认得常见人名。** 词典收了常见的中外名人姓名，中文、日语、英文名都有；人名不会挤掉同音的常用词。
- **自带使用指南。** Windows 在设置窗口里，Mac 在输入法菜单里，例子跟着你的拼音方案变；新装后第一次打字会提示一次。
- **完全离线，学习记录只存在本机。** 不联网，不上传任何输入。密码框不学习，有无痕模式。Windows 和 macOS 上可以把学习记录导出，拿到另一台电脑上导入；借用网盘文件夹同步还在开发中。详见[隐私说明](PRIVACY.md)。

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="website/images/candidates-verb-dark.png">
    <img src="website/images/candidates-verb-light.png" width="771" alt="小鹤双拼打 pcru，第一候选是「抛る」，下面小字注「ほうる」">
  </picture>
  <br>
  <sub>小鹤双拼 <code>pc</code>（抛）+ <code>ru</code>（る）→「抛る（ほうる）」（Windows）</sub>
</p>

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="website/images/macos-candidates-loanword-dark.png">
    <img src="website/images/macos-candidates-loanword-light.png" width="1126" alt="打 arubaito，第一候选是「アルバイト」，下面注「〔德〕Arbeit」；第二候选是「Arbeit」">
  </picture>
  <br>
  <sub><code>arubaito</code> →「アルバイト」，注出原词〔德〕Arbeit（macOS）</sub>
</p>

## 平台和状态

各平台共用同一个 Rust 核心引擎，平台外壳只负责和系统对接。

| 平台 | 实现 | 状态 |
|---|---|---|
| Windows 10 / 11（x64） | TSF，Rust | 能日常使用。[1.0.3 安装包](https://github.com/timqian1998/fusion-ime/releases/latest/download/fusion-ime-1.0.3-windows-setup.exe)（含 x64 和 x86 输入法、完整词典），还没有代码签名 |
| macOS | InputMethodKit，Swift | 能日常使用。[1.0.3 dmg](https://github.com/timqian1998/fusion-ime/releases/latest/download/FusionIME-1.0.3.dmg)，已签名、公证 |
| iOS / iPadOS 17 或更新 | 键盘扩展，Swift | 已在 [App Store 上架](https://apps.apple.com/app/id6845374281)（1.0.0，免费）。中国大陆的 App Store 暂未上架 |
| 安卓 | — | 计划中 |

## 从源码构建

需要：

- Rust stable（2024 edition）
- Python 3.12
- Windows：Visual Studio 2022 Build Tools（C++ 工具链）
- macOS：Xcode 26

构建产物、下载的原始数据和完整词典都放在仓库外的缓存目录 `FUSION_IME_HOME`。Windows 是 `%LOCALAPPDATA%\fusion-ime`，macOS 是 `~/Library/Caches/fusion-ime`，环境脚本会自动设好。

### 1. 加载环境

```sh
# macOS / Linux
. scripts/env.sh
```

```powershell
# Windows PowerShell
. scripts/env.ps1
```

### 2. 生成词典

完整词典由脚本从公开数据源下载并生成。每个数据源都会校验 SHA-256，来源和许可证见 [`data/sources.json`](data/sources.json)。分词需要几个 Python 包，建议装在 `FUSION_IME_HOME` 下的虚拟环境里。

```sh
python -m venv "$FUSION_IME_HOME/venv"
"$FUSION_IME_HOME/venv/bin/python" -m pip install -r tools/requirements.txt
"$FUSION_IME_HOME/venv/bin/python" -B tools/data/build_all.py
cargo run --release -p fusion-cli -- build-dict
cargo run --release -p fusion-cli -- verify-dict "$FUSION_IME_HOME/dict"
```

Windows 上虚拟环境里的 Python 在 `$env:FUSION_IME_HOME\venv\Scripts\python.exe`，其余命令相同。

只想跑测试时可以跳过这一步，仓库里自带小型测试词典 `data/fixtures/`。

### 3. 构建、测试和试用

```sh
cargo test --workspace
sh scripts/playground.sh            # Windows：powershell -File scripts/playground.ps1
```

试用台会在 `http://127.0.0.1:7878/` 打开一个本机网页，可以直接试打，并查看拼音切分和候选来源。

### 4. 安装到系统

- **Windows：** 见 [`platforms/windows/README.md`](platforms/windows/README.md)。注册时需要管理员权限。
- **macOS：** 见 [`platforms/macos/README.md`](platforms/macos/README.md)。
- **iOS：** 见 [`platforms/ios/README.md`](platforms/ios/README.md)。自己签名时，请把包名和 App Group（`io.github.timqian1998.fusionime`）换成你自己的。

## 目录

```
engine/      Rust 核心：拼音和罗马字解析、词典、候选排序、按键会话、C 接口、命令行工具、试用台
platforms/   各平台外壳：windows（TSF）、macos（IMK）、ios（键盘扩展）
tools/       Python 离线工具：词典构建、评测、图标、第三方声明
data/        双拼方案、数据源清单、测试词典
assets/      图标素材
website/     项目网页
```

## 文档

- [设计说明](docs/design/README.md)：目标、原则和整体结构
- [设计决策](docs/design/decisions.md)：语言识别、记忆、标点、外来语、辅助码等的取舍
- [双拼方案](docs/design/shuangpin.md)和[双拼键位对照表](docs/双拼键位对照表.md)
- [数据源调研](docs/research/data-sources.md)
- [引擎接口](engine/README.md)

## 许可证

融合输入法以 [GNU GPL 3.0（仅此版本）](LICENSE) 发布。Copyright (c) 2026 timqian1998。

本项目采用**双授权**：版权全部归项目所有者，所以所有者可以另行授权发布其他版本，例如 App Store 上的版本。开源版的授权始终是 GPL-3.0-only，不受影响。为了让双授权可行：

- 随软件分发的第三方代码和数据，只使用宽松许可，例如 MIT、Apache-2.0、BSD、Unicode、CC0、CC BY。完整清单见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。
- 接受外部代码贡献需要贡献者授权。协议还在准备，现在暂不接受代码和数据的 PR，欢迎提 issue。详见 [`CONTRIBUTING.md`](CONTRIBUTING.md)。

小鹤官方形码表的许可证不明，不随软件分发，需要你自己导入。

## 隐私和安全

- 隐私说明：[`PRIVACY.md`](PRIVACY.md)
- 报告安全问题：[`SECURITY.md`](SECURITY.md)
