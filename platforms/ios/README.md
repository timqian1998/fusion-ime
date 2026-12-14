# 融合输入法 iOS 原型

Apple Silicon 构建，最低系统为 iOS 17。容器 App 与键盘扩展的包标识分别为 `io.github.timqian1998.fusionime.ios` 和 `io.github.timqian1998.fusionime.ios.keyboard`。

## 容器 App

- 「开始」可打开本 App 的系统设置，也列出从「设置 → 通用」添加键盘的路径。添加后用地球键切换。「去试打」和「看使用指南」可直接切换标签。
- 「试打」按当前拼音方案展示中文、日语罗马字和英文例子。点卡片会清空试打框、聚焦并显示该例子的提示。拖动列表可收起键盘。
- 「指南」按主题介绍 iOS 触屏键盘的实际操作，例子跟随当前拼音方案。用完整词典核对试打和指南示例时，将 `FUSION_IME_FULL_DICT` 设为 `$FUSION_IME_HOME/dict` 后运行下方的 Swift 测试。
- 「设置」可调整拼音方案、标点、自动纠错、模糊音、候选语言、上屏后联想和无痕模式，也可确认后清除学习记录。键盘离线运行，打字、学习和读取设置均可在关闭完全访问时使用。「关于」提供 App 和引擎版本、离线词典状态、词典来源和许可证。

## 构建

从仓库根目录运行。依赖 Xcode 自带的 iOS SDK 和 Rust 的 `aarch64-apple-ios-sim`、`aarch64-apple-ios` 目标。

```sh
. scripts/env.sh
sh platforms/ios/scripts/build.sh
FUSION_IME_BUILD_NUMBER=2 FUSION_IME_BUNDLE_DICT="$FUSION_IME_HOME/dict" \
  sh platforms/ios/scripts/build.sh --device
output=$(sh platforms/ios/scripts/output-dir.sh)
python -B platforms/ios/scripts/check_bundle.py "$output/FusionIME.app"
python -B platforms/ios/scripts/check_bundle.py "$output/device/FusionIME.app"
```

第一条构建命令使用 `c_fixture` 生成的 10 个测试词典。第二条用完整词典构建模拟器包和真机架构链接检查包。脚本使用 `swiftc` 和目标 SDK，把 `FusionKit`、`KeyboardKit` 和 Rust 静态库链接到 App 与扩展。输出为 `$output/FusionIME.app`。添加 `--device` 时，`$output/device/FusionIME.app` 是无签名的真机架构产物。主工作区的 `$output` 为 `$FUSION_IME_HOME/ios`，任务副本使用 `$FUSION_IME_HOME/ios-<名字>`。App 与扩展的版本取自根 `Cargo.toml`。`FUSION_IME_BUILD_NUMBER` 接受从 1 开始、不带前导零的整数，默认 1，并写入两个包的 `CFBundleVersion`。上传新构建前使用高于已上传版本的构建号。

编译时把用户目录、cargo 目录和仓库目录换成固定的名字，签名前去掉 App 和扩展里的调试符号，归档的 dSYM 不受影响。程序里还有当前用户的目录时，脚本会停下。

词典放在 `PlugIns/FusionKeyboard.appex/dict/`，复制前后均做完整 CRC 校验。完整词典还会按内嵌来源核对 `data/sources.json` 和许可。构建会检查两个包根目录下的 `PrivacyInfo.xcprivacy`、版本和 App 的 1024 × 1024 图标。模拟器版用同一 App Group 权限依次签名扩展和 App，再验证签名。容器 App 自检从扩展包内读取同一份词典，扩展在运行时按需内存映射。原型包含 arm64 模拟器和 arm64 真机架构。若沙盒限制 CoreSimulatorService，导致 `actool` 无法编译 Icon Composer 图标，请在沙盒外运行构建命令。

## App Store 归档与导出

从仓库根目录在沙盒外执行。团队 ID 不进仓库：归档时从环境变量 `FUSION_IOS_TEAM_ID` 读，没有就读 `$FUSION_IME_HOME/ios-team-id` 的内容。归档使用该团队的本机 Apple Development 证书及其私钥，并为 App 与键盘各使用一份带 App Group 的有效开发描述文件。若缺少描述文件，按下文「真机签名与安装」的前两步准备。已有描述文件时，归档无需连接设备。默认词典取 `$FUSION_IME_HOME/dict`，语料归因文件从同一批次的 `$FUSION_IME_HOME/build` 中读取。可以用 `FUSION_IME_BUNDLE_DICT` 指定完整词典目录。

```sh
. scripts/env.sh
export FUSION_IME_BUILD_NUMBER=1
output=$(sh platforms/ios/scripts/output-dir.sh)
sh platforms/ios/scripts/build.sh --archive
archive="$output/FusionIME-$FUSION_IME_BUILD_NUMBER.xcarchive"
app="$archive/Products/Applications/FusionIME.app"
plutil -lint "$archive/Info.plist" platforms/ios/bundle/export-options.plist
codesign --verify --deep --strict "$app"
python -B platforms/ios/scripts/check_bundle.py "$app"
```

归档包含 `Products/Applications/FusionIME.app`、`dSYMs/`（App 和扩展的符号）及归档 `Info.plist`。App 的 `licenses/` 包含按实际词典生成的第三方声明和归因附件。脚本保留现有的同号归档。重新上传新构建时，先增大 `FUSION_IME_BUILD_NUMBER`。版本号三个平台共用，只在根 `Cargo.toml` 的 `[workspace.package] version` 里改，`build.sh` 打包时写进 App 和键盘；`info.plist` 里的 `0.0.0` 是占位。

已登录且有发布权限的用户可以选以下一条路径。

1. 执行 `open "$archive"`，在 Xcode 打开 Window → Organizer → Archives，选中归档，再点 Distribute App。选择 App Store Connect 并按提示验证、签名和上传。若出现 Manage Version and Build Number 选项，取消勾选以保留指定的版本和构建号。
2. 用命令行导出 `.ipa`，然后用 Transporter 登录并上传。`-allowProvisioningUpdates` 允许 Xcode 访问开发者账号并处理发布签名资产。

   ```sh
   xcodebuild -exportArchive \
     -archivePath "$archive" \
     -exportOptionsPlist "$output/FusionIME-$FUSION_IME_BUILD_NUMBER-export-options.plist" \
     -exportPath "$output/export-$FUSION_IME_BUILD_NUMBER" \
     -allowProvisioningUpdates
   ```


## 真机签名与安装

在沙盒外从仓库根目录运行。Xcode 须登录有签名权限的开发者账号，钥匙串须有 Apple Development 证书及私钥。先在 Xcode 的设备窗口或 Finder 确认真机的硬件 UDID，替换下面的变量。App 和键盘扩展均声明 App Group `group.io.github.timqian1998.fusionime`。[Apple 真机开发分发说明](https://developer.apple.com/documentation/xcode/distributing-apps-to-your-development-devices) · [App Group 配置说明](https://developer.apple.com/documentation/xcode/configuring-app-groups)

```sh
. scripts/env.sh
team='填入 Team ID'
udid='填入 iPhone 硬件 UDID'
output=$(sh platforms/ios/scripts/output-dir.sh)

# 1. 生成只用于获取描述文件的桩工程。
project=$(python -B platforms/ios/scripts/make_provisioning.py --team "$team")

# 2. 用自动签名获取两个开发描述文件，并在需要时注册这台 iPhone。
xcodebuild -project "$project" -scheme FusionIME \
  -destination "platform=iOS,id=$udid" -derivedDataPath "$(dirname "$project")/derived" \
  -allowProvisioningUpdates -allowProvisioningDeviceRegistration build

# 3. 构建完整词典真机包。
FUSION_IME_BUNDLE_DICT="$FUSION_IME_HOME/dict" sh platforms/ios/scripts/build.sh --device

# 4. 按描述文件给真机包签名。
python -B platforms/ios/scripts/sign_device.py --team "$team" --udid "$udid" "$output/device/FusionIME.app"

# 5. 安装已签名的真机包，输出包名和版本。
sh platforms/ios/scripts/install-device.sh "$udid"

# 6. 启动新进程执行自检，查看 M14 self-test PASS。
xcrun devicectl device process launch --console --terminate-existing --device "$udid" \
  io.github.timqian1998.fusionime.ios -- --self-test
```

桩工程生成在 `$FUSION_IME_HOME/ios-provisioning/` 下。设备已在开发团队注册时，可在第 2 步用 `-destination 'generic/platform=iOS'` 获取描述文件。如 Xcode 提示缺少 App Group，在开发者账号中确认该组已注册并关联到两个 App ID，再重跑第 2 步。签名脚本在 Xcode 当前和旧版的描述文件目录中查找两个包对应的开发描述文件，按创建日期选最新，并核对 Team ID、有效期、App Group 和硬件 UDID。两个描述文件须有同一个本机有效签名身份。安装入口也接受设备名。[Apple 描述文件说明](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles)

离线验证桩工程时，使用 `-destination 'generic/platform=iOS' CODE_SIGNING_ALLOWED=NO build`，其余工程、scheme 和构建目录参数照上面的命令，省略两个 `-allowProvisioning*` 参数。

## 真机日志与内存

1. 在 Mac 的「控制台」中选择连接的 iPhone，点击「开始」。按子系统 `io.github.timqian1998.fusionime.ios` 和类别 `keyboard` 筛选，在「操作」菜单勾选 Include Info Messages。完成试打后复制筛选结果。[查看连接设备日志](https://support.apple.com/guide/console/cnsl1012/mac) · [筛选日志](https://support.apple.com/zh-hans/guide/console/cnslbf30b61a/mac)
2. 自检结束后，从 iPhone 主屏幕正常打开「融合输入法」，由 App 在共享容器的 `fusion-ime/` 下写入版本号。按启用说明添加键盘，保持「允许完全访问」关闭。切到融合输入法后，记录 `app_group container=1/0 read=1/0 write=1/0`。三项分别表示能取得共享容器 URL、读到 App 的探针文件、写入键盘自己的临时探针文件。键盘会尝试删除临时文件。设置由容器 App 写到 App Group。键盘读取设置和清除请求，学习记录仍保存在键盘自己的容器中。[Apple 键盘访问权限说明](https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard)
3. 用完整词典在刚启动的键盘扩展中输入 `zhongguo`，停一秒记录 `typing-idle`。收起再弹出五次后复测，并记录展开候选、关闭面板与收起的采样。用 `Keyboard memory` 的 `phys_footprint_bytes` 记当前值、`ledger_phys_footprint_peak_bytes` 记同一进程的峰值。按 `instance` 对照 `Keyboard load`、`Keyboard ready frame`、`Keyboard slow key` 及各阶段的内存日志。容器 App 自检的内存是容器进程的值。
4. 在备忘录快速交替用空格、点候选、数字键、标点和回车上屏，分别在上屏后停顿和马上接下一个字母。看 `Keyboard commit` 和 `Keyboard slow commit`，同时核对宿主文字、联想和 `touches` 汇总。慢速选字时检查输入框内已有拼音的替换，快速选字时检查合并窗口内尚未显示的拼音是否直接转成候选文字。

收起键盘后，键盘扩展在自己的 Application Support 目录中保存最近 20 次显示的数字汇总，关闭完全访问时也使用这个目录。每项记录样本数、P50、P95、最大值和最先取得的五个样本。按下反馈量到图层事务提交，键到绘制沿用 `Keyboard slow key` 的口径和 16 ms 门槛。写入耗时量到宿主的 `setMarkedText` 返回，合并写入时的触摸到写入耗时对应实际写入的最后一个键。地球键的反馈由 UIKit 管理。`build` 是构建号，`peak_footprint_bytes` 是键盘进程启动以来的内存峰值，收起时读一次。同一个进程里峰值只升不降，比上一项小说明键盘重新启动过。1.0.3 (8) 和更早的构建没有这两项。若写入失败，控制台的 `Keyboard performance report could not be saved, appearance=` 后面会带本次显示的数字汇总。

**只复制 `keyboard-perf.json` 这一个文件。整个目录还包含用户的私密学习记录 `memory.log`。**

```sh
mkdir -p "$FUSION_IME_HOME/ios-perf"
xcrun devicectl device copy from --device "$udid" \
  --domain-type appDataContainer --domain-identifier io.github.timqian1998.fusionime.ios.keyboard \
  --source "Library/Application Support/fusion-ime/keyboard-perf.json" \
  --destination "$FUSION_IME_HOME/ios-perf/keyboard-perf.json"
```

如果 `xcrun xctrace list templates` 列出了 `Logging`，也可从命令行录制并用目录中的日志表 schema 导出 XML。模板列表没有 `Logging` 时，用上面的「控制台」步骤。

```sh
trace=$(mktemp -d "$FUSION_IME_HOME/ios-device-log.XXXXXXXX")/keyboard.trace
xcrun xctrace record --template Logging --device "$udid" --all-processes --time-limit 60s --output "$trace"
xcrun xctrace export --input "$trace" --toc
# 把 <schema> 替换成目录中日志表的 schema。
xcrun xctrace export --input "$trace" --xpath '/trace-toc/run[@number="1"]/data/table[@schema="<schema>"]'
```

## 模拟器验收

在可访问模拟器的环境中，以完整词典构建后执行。

```sh
sim=6E78EF45-3E12-488E-A6F4-6396E16D9DBB
xcrun simctl boot "$sim"                   # 设备已启动时跳过
xcrun simctl bootstatus "$sim" -b
xcrun simctl install "$sim" "$output/FusionIME.app"
xcrun simctl launch --console-pty "$sim" io.github.timqian1998.fusionime.ios --self-test
xcrun simctl launch "$sim" io.github.timqian1998.fusionime.ios
```

自检打印候选、中文和纯英文逗号、release 按键 P50/P95、加载及首串候选耗时、进程物理内存及峰值。`commit_ms` 按空格与点选非首个完整候选分别输出 P50/P95。`learning=1` 关闭无痕模式，学习记录写入临时目录，结束时删除。`commit_engine_ms`、`commit_learning_ms` 和 `prediction_query_ms` 分别量会话选词、学习入账和联想查询。`prediction_ready_ms` 量从空格上屏事件开始到联想候选就绪的时间。自检使用本地测试宿主并当场执行下一帧工作，真机上的宿主往返及等待下一帧的时间见扩展日志。成功时输出 `M14 self-test PASS` 并以 0 退出。

打开 iPhone 17 Pro 模拟器后，在「设置 → 通用 → 键盘 → 键盘 → 添加新键盘」添加「融合输入法」。保持「允许完全访问」关闭。若宿主不显示屏幕键盘，在模拟器的键盘菜单中断开硬件键盘或切换显示软件键盘。

先在容器 App 的试打框和备忘录试打，再到 Safari 和信息复查。切到融合输入法，确认键盘能出现，核对竖屏 48 pt 候选栏和 215 pt 按键区，以及横屏约 208 pt 的总高度。输入 `zhongguo`、空格、底行逗号，确认上屏「中国，」。切到纯英文，确认键帽和上屏字符都是半角 `,`。同时检查候选横滑、展开后纵向滚动与右侧语言筛选、长按删除和标点、切换键盘、移光标及收起键盘。移动光标或收起键盘时，宿主应保留已显示的拼音并取消标记。

M14 验收已在 iOS 26.5 模拟器确认，关闭完全访问时，扩展仍可写入自己的容器并挂载学习记录。在容器 App 改方案和联想开关后重新弹出键盘确认生效，再发出一次清除请求，检查键盘只处理一次。

在另一个终端观察键盘扩展日志。用刚启动的扩展试打 `zhongguo`，停一秒记录打字峰值和稳定值。展开候选并点选上屏，确认按键区恢复、联想留在候选栏。切换数字面板和深浅色，各停一秒观察内存。再收起并弹出键盘五次，复查同一进程里的加载次数、控制器释放和内存变化。键盘显示时切换系统深浅色，检查按键区、候选栏和新弹出的气泡。峰值按进程生命周期累计，先测打字便于区分后续操作。

```sh
xcrun simctl spawn "$sim" log stream --style compact --level info \
  --predicate 'subsystem == "io.github.timqian1998.fusionime.ios" AND category == "keyboard"'
mkdir -p "$FUSION_IME_HOME/screenshots/m14e"
xcrun simctl io "$sim" screenshot "$FUSION_IME_HOME/screenshots/m14e/simulator.png"
```

- 同一进程只输出一次 `Engine ready`。`Keyboard load` 的 `load_ms` 从控制器 `viewDidLoad` 量到引擎就绪。`Keyboard ready frame` 的 `appearance_to_ready_ms` 从每次 `viewWillAppear` 量到最终尺寸下的首个就绪帧绘制完成，并记录该帧的宽高。`ready_before_appearance=1` 表示引擎在这次弹出之前已经就绪。按 `instance` 对照控制器的 `deinit` 日志。
- `Keyboard layout` 记录键盘视图和窗口的宽高、目标高度和方向。`Keyboard viewport drawn` 标出首帧图层使用的宽高和缩放。竖屏目标为 263 pt，紧凑横屏为 208 pt。
- `Candidate bar first_key_to_draw_ms` 单独记录每次弹出后的首键。`key_to_draw_ms` 汇总其余提交给会话的按键，每 32 个样本、达到八个字母后的停顿及收起键盘时输出。单键超过 16 ms 时，`Keyboard slow key` 记录该帧更新的区域、是否建立了新视口、候选数及组字长度。
- `Keyboard key` 的 `engine_ms` 量会话按键或标点调用，`candidate_draw_ms` 量候选栏排版及图层更新。按 `instance` 和 `key` 关联 `Keyboard host` 的 `set_marked_text_ms`。合并写入记在最后一个待写键上，`coalesced=1`。
- `Keyboard commit` 按 `method=space|candidate|digit|punctuation|enter` 记录上屏。`event_to_host_ms` 从触摸抬起或触发按键到宿主提交调用返回，`event_to_insert_ms` 量到 `insertText` 返回。有宿主标记时走 `setMarkedText` 替换和 `unmarkText`，没有调用 `insertText` 时 `event_to_insert_ms=-1`。`engine_ms`、`learning_ms`、`insert_ms`、`marked_ms`、`prediction_ms` 和 `candidate_draw_ms` 分别量选词、学习入账、插入、标记提交、联想查询及候选栏的 CPU 绘制耗时。`prediction_ready_ms` 包含等待下一帧和联想候选栏更新。未在本次采样内更新候选栏或绘出联想时，相应字段为 `-1`。
- `prediction=available|empty|cancelled|none` 分别表示查询有结果、无结果、因后续输入或光标变化取消、无待查联想。上屏前往返总耗时或任一上屏后阶段超过 16 ms 时，单次明细记为 `Keyboard slow commit`。每 32 个上屏和收起时汇总 `event_to_host_ms` 的 P50/P95/max。日志仅含操作类型和耗时。
- `Keyboard memory` 记录当前 `phys_footprint_bytes`、进程峰值 `ledger_phys_footprint_peak_bytes`，以及分配器在用和保留的字节数。`layer_count` 是当前实例键盘视图的图层总数。`drawing_pixels` 按图层尺寸和缩放统计有位图内容的像素，含隐藏按键、滚动候选、面板和弹出的气泡。对照第 5 次弹出的打字峰值 ≤ 48 MB 和 `typing-idle` 当前值 ≤ 45 MB。
- 查看 `expanded`、`numbers`、`symbols` 和对应的关闭阶段。面板操作一秒后有对应的 `-idle` 样本。打开面板的目标为 ≤ 50 MB。旋转和深浅色更新分别看 `rotated`、`appearance`。要量单项操作的峰值，可从新进程单独测该项，与稳定值相差应 ≤ 2 MB。
- 按 `instance` 对照 `before-hidden`、`hidden-cleared` 和 `hidden`。`hidden-cleared` 在清理图层并请求提交后记录，`drawing_pixels` 应为 0。对照 `typing-idle` 和 `hidden` 的物理内存，并用 `footprint` 的 CoreAnimation 分项核对系统侧的保留量。
- 收到系统的内存警告时输出 `memory-warning` 和 `memory-warning-cleared`。键盘会放掉看不见的图（123 页后面的字母页、滚动的预取部分）和字体缓存，屏幕上的内容不变。模拟器里可用 `xcrun lldb -p <键盘进程号> -b -o 'expr -l objc -- (void)[[UIApplication sharedApplication] _performMemoryWarning]' -o detach` 触发。挂过调试器的进程占用偏大，它的数不要和平时的比。
- 比较两个版本的内存时，在刚启动的进程里做同一串操作，每种至少测三次，报中位数和范围。分配器会留着一部分已经释放的页，系统有时把它们计入 `phys_footprint_bytes`、有时不计，同一个版本会差 4–5 MB。`malloc_in_use_bytes` 只算在用的，判断有没有多占时看它。模拟器先处于外接键盘模式、再调出软键盘时，起步会多约 5 MB，不要和直接弹出的比。
- `Learning storage` 的 `writable=1 attached=1 full_access=0` 对应已通过写入探测并挂载学习记录。学习存储出错时，空闲候选栏显示「学习记录没能保存」。`settings source=group|local|default` 标明这次弹出的设置来源。`clear-memory handled request=…` 标明已清除学习并在扩展容器记录请求。

## macOS 测试和截图

```sh
. scripts/env.sh
output=$(sh platforms/ios/scripts/output-dir.sh)
cargo build --release -p fusion-ffi
fixture=$(mktemp -d "$FUSION_IME_HOME/m14-fixture.XXXXXXXX")
cargo run -p fusion-ffi --example c_fixture -- "$fixture"
FUSION_IME_TEST_DICT="$fixture/session" swift test --disable-sandbox \
  --package-path platforms/ios --scratch-path "$output/swift" --arch arm64
swift run --disable-sandbox --package-path platforms/ios --scratch-path "$output/swift" \
  --arch arm64 -c release m14-reference "$FUSION_IME_HOME/dict" "$output/m20b-screenshots"
swift run --disable-sandbox --package-path platforms/ios --scratch-path "$output/swift" \
  --arch arm64 -c release m14-reference --typing-timing "$FUSION_IME_HOME/dict"
sh scripts/check.sh
```

`m14-reference` 用完整词典运行容器 App 共用的自检，并在上屏基准中额外输出离屏绘制的 `candidate_draw_ms`。`--typing-timing` 也对照改动前后的交叠触摸，实测引擎和离屏图层处理时间，并在虚拟时钟上模拟触摸间隔和宿主写入耗时。给出截图目录时，它还把扩展使用的图层离屏合成为竖屏 402 × 263 pt 和横屏 724 × 208 pt 的 @3x PNG，同时生成模糊音页面的 SwiftUI 预览。按键和面板的底色、圆角、阴影由图层属性绘制。Core Text 字形和图标各自使用小位图。离屏截图用纯色模拟宿主背景。系统材质、输入框内的组字样式、触摸和回调由模拟器验收。

## 按键说明

- 键帽高亮和气泡在按下时先提交。空闲时立即将新的组字串标记在宿主输入框中，触摸在一帧内密集到达或赶上前一次宿主写入时，合并为一次最新写入。候选栏支持横滑。点右侧箭头后可纵向滚动继续查询，右侧「全 / 中 / 日 / 英」切换筛选。日语读音等注释仅在展开时展示。
- 空格选当前页第一项。未在组字时，按住空格左右滑动可以移动光标。组字时回车按共享会话上屏原字母及已分步选中的前缀。数字键先执行空格选字，如有余键则完成当前组字，再插入数字。空闲数字直接输入。
- 退格、`⇧` 和翻页键在按下时生效。退格长按连删。`⇧` 单击只影响下一个字母，双击锁定大写，锁定后单击解除，按住时可连点大写字母。`123`、`#+=` 或「拼音」可按住滑到字符键，松手输入并回到原来那页。底行「中 / 英」切换纯英文直输。
- 底行标点键和 `123`、`#+=` 两页的标点键帽显示单次点击会出的字。默认「跟着语言」按整句话判断，中文、日语句子用全角中文标点，英文句子用半角。数字沿用句子的标点样式。选择「总是全角」后，英文句子也用全角。组字时按标点先上屏首选，再把它计入当前句子，`<`、`>`、`=` 也一样。iOS 上没有翻页键。`123` 页的「.」和「。」是两个固定的键（M35）：键帽和上屏不看前文、标点设置和纯英文直输，连按也不互换，组字时同样先上屏首选；正在打网址或邮箱时，「.」接到输入串里。连按逗号可在「，」「、」「,」之间切换，纯英文直输使用半角。长按可拖到选项或松开后点选。显式选择的中文标点会先处理当前组字，再按所选字符上屏。
- 在容器 App 里修改方案、标点和候选选项，或确认清除学习。「输入 → 标点」可选「跟着语言」（默认）或「总是全角」。「输入 → 模糊音」可逐对开关，也可按节全开或全关。键盘下次弹出时读取 App Group 中的设置。共享设置不可读时用扩展容器里的旧设置，缺少旧设置时用手机默认值。
