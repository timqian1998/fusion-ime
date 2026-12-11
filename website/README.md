# 项目网页

融合输入法的介绍页：静态 HTML、CSS 和几个小脚本，没有 Cookie、统计、外部字体或第三方库。平时不发任何网络请求；只有访客点了「自己打打看」，才同源下载试打用的引擎和词典（`fusion-web.js`、`try/`）。

| 文件 | 内容 |
|---|---|
| `index.html` | 中文首页（主页面） |
| `en/index.html` | 英文简版。内容跟着中文页改，两页右上角互相切换 |
| `style.css` | 样式，两页共用。主色 `#534AB7`，跟随系统浅色和深色。动效时长在 `:root` 的 `--m-*`，首屏背景的颜色在 `--fx-*` |
| `site.js` | 首屏的候选窗演示（逐键播放、候选重排滑动、上屏飞入）、在线试打的界面、首屏背景着色器（WebGL）、引擎流程图的连线和光点、统一的暂停按钮。演示节奏在文件开头的 `T` |
| `fusion-web.js` | 试打的引擎接口（O04 生成，ES module），按需由 `site.js` 动态载入 |
| `try/` | 试打的 wasm、网页词典、清单和第三方声明。生成物，不进仓库，见下文「在线试打」 |
| `ime-demo-data.js` | 演示数据：引擎对 5 个例子逐键的真实候选，见下文「演示数据」 |
| `images/icon.svg` | 「融」字图标，从 `assets/icon/fusion.svg` 拷来 |
| `images/*.png` | Windows 版和 macOS 版截图，来源见下表 |
| `media/fusion-ime-promo.mp4` | 宣传片，50 秒，1920×1080，H.264 + AAC，中文配音、字幕在画面里，见下文「宣传片」 |
| `media/fusion-ime-promo-poster.webp` | 宣传片封面，取片中一帧，1280×720 |
| `media/fusion-ime-promo-credits.txt` | 宣传片的素材来源与许可（中英文），视频下方的「素材来源」链接指向它 |

## 本机预览

直接用浏览器打开 `website/index.html` 即可。也可以起一个本机服务：

```sh
python -m http.server 8000 --directory website
```

然后打开 `http://127.0.0.1:8000/`。

## 动效约定

- 首屏背景是一个 WebGL 着色器，半分辨率绘制；离开视口或标签页隐藏时停画。手机和「减少动态效果」下只画一帧。没有 WebGL 时显示 CSS 渐变。
- 候选窗演示和流程图光点会一直动，右下角有暂停按钮（全页共用一个状态）。「减少动态效果」下演示停在第一页，不循环。
- 中英文两页之间用浏览器的跨页过渡（View Transitions）淡入淡出，不支持的浏览器直接跳转。
- 悬停：按钮上移 1px、按下下沉；文字链接的下划线从左往右画出。

## 在线试打

首屏「自己打打看」把演示换成真实引擎：自动播放停下，输入框接管键盘，候选窗沿用演示的样式和动效，数字键或点击选词，`-` `=` 或点 ‹ › 翻页，Tab 切换语言，可切全拼、小鹤双拼、微软双拼。按键、候选、学习都在浏览器里，学习记录只在内存里，关页就没了。「回到演示」恢复自动播放。手机和平板（没有悬停、指针粗）不提供试打，只显示「请用电脑打开」。系统输入法正在组字时提示先切到英文。

从仓库根目录加载 `. ./scripts/env.ps1` 或 `. ./scripts/env.sh` 后，`python tools/build_web_try.py` 默认把产物写到 `FUSION_WEB_TRY_DIR`。主目录用 `FUSION_IME_HOME/web-try/`，`work/<名字>` 下的副本用 `web-try-<名字>/`，linked worktree 用 `web-try-wt-<名字>/`。变量未设置时使用 `FUSION_IME_HOME/web-try/`。

本机预览要把文件生成到 `website/try/`（已加进 `.gitignore`）：

```sh
python tools/build_web_try.py --out website/try
```

需要 Rust 的 `wasm32-unknown-unknown` 目标和 `FUSION_IME_HOME/dict/` 里的完整词典。所有来源都须在 `data/sources.json` 登记且允许分发。支持流式解压的浏览器会下载预压缩的 Wasm 和词典，其他浏览器下载原文件。第三方声明提供可直接打开的 `third-party-notices.txt`。没有 `try/` 时点按钮会提示载入失败，演示照常。

O08b 生成的八份网页词典共 20.70 MB，gzip 共 8.23 MB，其中中文词表为 9.38 MB。网页中文按词频筛选普通词和有语料读音的人名，另保留一部分仅来自 Wikidata 的人名，并同步重建中文二元模型的词 ID。同一个人的中文写法被裁掉时，网页包也裁掉对应的拼音英文人名。中文词表上限为 12 MB，八份词典总上限为 22 MB。[筛选规则与测试命令](../engine/fusion-web/README.md)

## 演示数据

`ime-demo-data.js` 由引擎生成，不要手改。生成方法：用完整词典对每个例子跑 `fusion-cli session --dict full <按键>`（全拼），每一键记下当前页 9 个候选。候选下面的小字按 Windows 外壳的规则（`candidate_display::candidate_note`）：外来语注原词，纯汉字日语词注假名读音。例子：`xiaoku`、`tsunami`、`keyboard`、`arubaito`、`nihaoshijie`。`computer`、`coffee` 后面跟着不通的中文整句候选，没有选。

流程图里的分数和三路候选来自 `fusion-cli candidates --dict full --explain xiaoku`：中文 35、日语 38、英文 0，中文主场优势 12，`winner_reason` 为 `chinese_margin`。

## 宣传片

首页英雄区下面的「50 秒看一遍」，英文页同一位置。视频不自动播放（片子有配音），`preload="none"`，点播放之前只加载约 20 KB 的封面。

片子是用代码做的动态排版短片，工程不在本仓库，这里只放成片。画面里每一组候选都是引擎（`fusion-cli session --dict full`）的真实输出。第三方素材和许可。完整署名写在 `media/fusion-ime-promo-credits.txt`，视频下方那行小字里的「素材来源」（英文页 Credits）链接到它：

| 素材 | 来源和许可 |
|---|---|
| 配音 | ElevenLabs 生成 |
| 字体 | Noto Sans SC、Noto Sans JP，SIL Open Font License 1.1 |
| 乐器采样 | VCSL（马林巴、颤音琴、钢片琴）、FreePats（电贝斯），CC0 |
| 鼓采样 | 「MuldjordKit」，作者 Lars Muldjord（drumgizmo.org），FreePats 版，CC BY 4.0，**要求署名**：署名文件和指向它的链接都不能删 |
| 音效 | 代码合成 |

换新版成片时，去掉元数据并把索引放到文件开头，浏览器才能边下边播：

```sh
ffmpeg -i <成片>.mp4 -map 0 -c copy -map_metadata -1 -movflags +faststart website/media/fusion-ime-promo.mp4
ffmpeg -i <封面>.jpg -vf scale=1280:-2 -map_metadata -1 -c:v libwebp -quality 82 website/media/fusion-ime-promo-poster.webp
```

## 截图来源

### Windows 版（无前缀）

离屏截图，原图在 `FUSION_IME_HOME/screenshots/` 下。拷进来时用 Pillow 重新保存，去掉了 PNG 里的元数据。

| 文件 | 原图 | 网页里用在 |
|---|---|---|
| `candidates-xiaoku-light.png` / `-dark.png` | `web-xiaoku/xiaoku-{light,dark}-192.png`：`render_mixed_kana_note_screenshots` 的输入临时换成全拼 `xiaoku`、200% 缩放渲染，没有提交改动 | README 首图 |
| `candidates-mixed-light.png` / `-dark.png` | `t55b/uju-medium-light-150.png` / `t55b/uju-medium-dark-100.png` | 没用 |
| `candidates-sentence-light.png` | `t55b/nihaoshijie-11-nihaoshijie-light-100.png` | 没用（没有深色版，改用 macOS 版） |
| `candidates-verb-light.png` / `-dark.png` | `t59/pcru-light.png` / `t59/pcru-dark.png` | 日语动词示例，README |
| `settings-input-light.png` / `-dark.png` | `t53/after/input-light-150.png` / `t53/after/input-dark-100.png` | 「像系统自带的一样」 |

### macOS 版（`macos-` 前缀）

由 `fusion-imk --website-screenshots DICT OUT` 用完整词典和默认设置离屏渲染（M21），浅色、深色各一张，2 倍像素。HTML 里的宽高写像素的一半。PNG 是透明底，自带面板的圆角和阴影，所以用 `.shot-bare`，不再加边框和阴影。

| 文件 | 内容 | 网页里用在 |
|---|---|---|
| `macos-candidates-mixed-*.png` | 小鹤 `uju` → 繕う、would you、ウジュー | 没用（首屏改成实时演示，例子换成全拼 `xiaoku`） |
| `macos-candidates-sentence-*.png` | 全拼 `nihaoshijie` → 你好世界 | 中文整句示例 |
| `macos-candidates-loanword-*.png` | `arubaito` → アルバイト〔德〕Arbeit | 外来语示例，README |
| `macos-candidates-verb-*.png` | 小鹤 `pcru` → 抛る | 没用（日语动词示例用 Windows 版，两个平台都露面） |
| `macos-candidates-chinese-*.png` | 全拼 `zhongwen` → 中文 | 没用 |
| `macos-settings-*.png` | 设置窗口 | 「像系统自带的一样」 |
| `macos-menu-*.png` | 菜单栏的输入法菜单 | 「像系统自带的一样」 |

没用上的图先留着，以后换图或做别的页面时可以用。

**不要用「关于」页的截图**（`t49/about-*`、`t53/after/about-*`）：上面显示了本机的词典路径，带着用户名。换截图前先看一遍，确认画面里没有本机路径、用户名或真实的学习记录。

## 发布

工作流保存在 `tools/public/overlay/.github/workflows/pages.yml`。导出公开镜像时，overlay 会把它放到镜像的 `.github/workflows/pages.yml`，因此部署只在公开仓库运行。导出前在当前 checkout 加载环境脚本，再运行 `python tools/build_web_try.py`。导出脚本默认从 `FUSION_WEB_TRY_DIR` 读取产物，变量未设置时使用 `FUSION_IME_HOME/web-try/`，也可以用 `--web-try-dir DIR` 指定目录。导出脚本核对清单列出的文件大小和 SHA-256，扫描通过后将清单及列出的文件纳入镜像的 `website/try/`。只预检文档时可用 `--dry-run --allow-missing-web-try`。工作流直接上传 `website/` 中的静态文件。

公开仓库建好并推送 `main` 后，打开 **Settings → Pages**，在 **Build and deployment → Source** 选择 **GitHub Actions**。首次发布可在 **Actions** 中手动运行 **Deploy website to GitHub Pages**，选择 `main`。之后推送到 `main` 的网页或工作流改动会自动部署。默认地址为 `https://<用户名>.github.io/<仓库名>/`。[GitHub Pages 发布设置](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site)

### 下载链接

下载按钮用 GitHub 的稳定地址 `https://github.com/timqian1998/fusion-ime/releases/latest/download/<文件名>`，总是指向最新一个正式 Release 里同名的附件。1.0.0 的文件名：

- `FusionIME-1.0.0.dmg`（Mac 的 `release.sh` 生成）
- `fusion-ime-1.0.0-windows-setup.exe`（`tools/package_windows.py` 生成）
- `SHA256SUMS.txt`：每行 `<sha256>  <文件名>`，例如在放两个安装包的目录里运行 `shasum -a 256 FusionIME-1.0.0.dmg fusion-ime-1.0.0-windows-setup.exe > SHA256SUMS.txt`。README 开头的「交给 AI 助手安装」prompt 要用它核对，**每个 Release 都要带上**。O06 会把这一步做成脚本。

点下载按钮时，`site.js` 先向 GitHub API 查一次 `releases/latest` 里有没有这个文件名（只在点击时请求一次，不带 Cookie 和来源页），没有就在卡片下面显示「还在上传」的提示，不跳到 404；查询失败时照常跳转。按钮上的 `data-asset` 要和附件名一致。

文件名带版本号，所以每次发新版都要同时改：两个网页的下载区（按钮地址和版本号）、README 的平台表。Release 不能是草稿或预发布，否则 `latest` 找不到它，下载按钮会 404。大陆下载镜像还没做，网页上不放镜像链接。

### 域名 fusionime.com

`fusionime.com` 和 `www.fusionime.com` 经 CDN 代理到 GitHub Pages，源站是 `https://timqian1998.github.io/fusion-ime/`，CDN 在回源路径前加 `/fusion-ime`，并强制 HTTPS。仓库的 Settings → Pages 里**不填 Custom domain**：填了以后 GitHub 会把 github.io 地址跳到 fusionime.com，而 CDN 回源又去 github.io，会无限跳转；工作流部署时也不读 `CNAME` 文件，所以 `website/` 里不放它。网页 `<head>` 的 canonical 指向 fusionime.com，避免两个地址重复收录。网页里的链接都写成带斜杠的相对地址（`en/`），不会触发 GitHub 的目录跳转。缓存跟随源站（GitHub Pages 给 `max-age=600`），发布后最多约 10 分钟各地更新。CDN 账号的具体配置由维护者另行记录，不在公开仓库里。

## 待补

- iOS 的截图（等 iOS 键盘定稿后由 Mac 会话出）；
- 日语版（可选，还没定）。
