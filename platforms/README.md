# platforms/

各平台的输入法外壳。它们都调用 `engine/` 里的同一个 Rust 核心。

| 目录 | 平台 | 系统接口 | 语言 | 状态 |
|---|---|---|---|---|
| `windows/` | Windows | TSF | Rust（windows crate） | 第一优先，阶段 3 |
| `macos/` | macOS | InputMethodKit | Swift | 第二优先，在另一台 Mac 上开发 |
| `ios/` | iOS | 键盘扩展 | Swift | 第二优先，在另一台 Mac 上开发 |
| `android/` | 安卓 | InputMethodService | Kotlin | 最后 |

在 Mac 上开始开发时：

1. 先运行 `. scripts/env.sh`，构建产物会放到 `~/Library/Caches/fusion-ime`，不进项目文件夹。
2. 用 `tools/` 里的 Python 脚本重新生成词典。词典不放在仓库里。
3. Xcode 工程放在 `platforms/macos/`、`platforms/ios/` 下，`xcuserdata/` 和 `DerivedData/` 已在 `.gitignore` 里忽略。
