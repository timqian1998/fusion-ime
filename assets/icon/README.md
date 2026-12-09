# 融合输入法图标

紫色 `#534AB7` 平涂，白色「融」字。字形按实际笔画边界居中，常规字高为底板高度的 60%。

| 文件 | 物理像素 | 版式 |
| --- | --- | --- |
| `fusion.icns` | 16、32、64、128、256、512、1024，含 @2x 条目 | 按 1024 画布居中绘制 824 × 824 底板，连续曲率圆角约 185 px。各尺寸同比缩放，无投影。 |
| `fusion.ico` | 16、20、24、32、40、48、64、256 | 圆角约为底板边长的 20%。16–24 px 底板紧贴画布，32 px 起每边留画布宽度的 1/32。 |
| `fusion-template.png`、`fusion-template@2x.png` | 16、32 | 底板占画布宽高的 7/8、3/4，圆角半径为画布边长的 5/32。RGB 全黑，字形通过 alpha 镂空。 |
| `fusion.svg`、`fusion-1024.png` | 矢量、1024 | 底板紧贴画布，圆角半径约为边长的 20%。 |
| `fusion.icon/` | 矢量（Icon Composer） | iOS App 图标，见下节。 |

| 小尺寸 | 字重 | 字面高度 | 相对居中的偏移 |
| --- | --- | --- | --- |
| Windows 16 px | Heavy | 12 px | 向右、向下各 0.25 px |
| Windows 20 px | Heavy | 14 px | 向下 0.25 px |
| Windows 24 px | Heavy | 14 px | 向下 0.25 px |
| macOS 应用 16 px | Heavy | 10 px | 向下 0.25 px |
| macOS 输入源 16 px | Heavy | 9 px | 向下 0.25 px |
| macOS 输入源 32 px | Bold | 16 px | 居中 |

其余尺寸用 Bold，保持字面居中和 60% 字高。

## iOS App 图标

`fusion.icon/` 是 Icon Composer 格式（M22），由 `platforms/ios/scripts/build.sh` 用 `actool` 编进容器 App。键盘扩展不放图标。图标出现在主屏幕和「设置 → App」列表里；iOS 26 的「设置 → 通用 → 键盘」列表不给任何键盘显示图标。

- `icon.json`：
  - 背景满版纯色 `#534AB7`，正方形不画圆角，由系统裁形；
  - 一组一层，阴影、半透明用 Icon Composer 的默认值。
- `Assets/rong.svg`：白色「融」字，1024 画布，Bold，按笔画边界居中，字高 60%；字形层开玻璃效果。`Assets` 文件夹名是 Apple 规定的。
- **深色外观**：背景用系统的深色底，字形改成浅紫 `#A9A3F3`。
- **透明、着色外观**：由系统从图层生成。
- **iOS 17、18**：`actool` 按最低版本 17.0 另外生成浅色、深色、着色三张平面图，以及 `CFBundleIcons`。

预览可以用 Xcode 自带的 `ictool` 渲染，不需要打开 Icon Composer：

```console
ictool assets/icon/fusion.icon --export-image --output-file out.png --platform iOS --rendition Dark --width 1024 --height 1024 --scale 1
```

`ictool` 位于 `/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/`。`--rendition` 可选 `Default`、`Dark`、`ClearLight`、`ClearDark`、`TintedLight`、`TintedDark`。

## 重新生成

在项目根目录运行：

```console
python tools/build_icons.py
python tools/build_icons.py --check
python -B -m unittest tools.test_build_icons
```

生成器仅依赖 Python 标准库和 `glyph-rong.json`。固定点光栅器用 4 × 4 超采样和非零环绕填充，累积预乘 alpha 后写成带 sRGB 标记的直通 alpha PNG。PNG 使用固定的 DEFLATE 编码，避免系统 zlib 版本影响输出。检查模式逐字节对照八个生成文件。

生成时另写出 `FUSION_IME_HOME/screenshots/t50/preview.svg`。用浏览器打开后保持 100% 页面缩放，可以对照四种底色和两种放大倍率。预览中的输入源图显示原始黑色和透明度。

## 字形来源

「融」（U+878D）取自 Adobe 思源黑体简体中文 Source Han Sans SC 2.005R。© 2014–2025 Adobe，SIL Open Font License 1.1。仓库保存该字的两套轮廓和来源信息。字体文件只保存在 `FUSION_IME_HOME/raw/source-han-sans-2.005r/`。

| 字重 | SHA-256 | 下载 |
| --- | --- | --- |
| Bold | `df2b90f5bcc6d01dfc964cec5f6d535d6b6aebd26ed7fd79a9c1b3f2112fcb6b` | [Adobe OTF](https://raw.githubusercontent.com/adobe-fonts/source-han-sans/2.005R/OTF/SimplifiedChinese/SourceHanSansSC-Bold.otf) |
| Heavy | `6374b11bc4c2cd4bd7be1a1d64cf5047906c8a6a025c64e023c6792e50ba985e` | [Adobe OTF](https://raw.githubusercontent.com/adobe-fonts/source-han-sans/2.005R/OTF/SimplifiedChinese/SourceHanSansSC-Heavy.otf) |

图标是使用字体制作的图形作品。字体安装、分发与修改适用上游许可。 [Adobe 发布页](https://github.com/adobe-fonts/source-han-sans/releases/tag/2.005R) · [Adobe 许可](https://github.com/adobe-fonts/source-han-sans/blob/2.005R/LICENSE.txt) · [SIL 关于图形作品的说明](https://openfontlicense.org/ofl-faq/#1-1)

只有重新提取字形时才需要 `tools/requirements.txt` 中的 `fonttools==4.68.0`（MIT）。在项目规定的缓存虚拟环境安装这一项后运行 `python tools/extract_icon_glyph.py`。提取器会在缓存缺少字体时从上游下载，校验 SHA-256 后导出坐标、字面边界和轮廓方向。
