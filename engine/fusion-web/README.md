# 网页试打

每次 `FusionWeb.load` 建立一个独立会话。加载时同源下载 Wasm、清单和词典，按键、候选、前文和学习记录全部在本地处理。学习记录随该 Wasm 实例释放。

## 构建与测试

在仓库根目录先加载 Windows 的 `. ./scripts/env.ps1` 或 macOS 的 `. ./scripts/env.sh`。构建需要 Rust 的 `wasm32-unknown-unknown` 目标和 `FUSION_IME_HOME/dict/` 中的完整词典。缺少目标时，用 `rustup target add wasm32-unknown-unknown` 补齐。

```text
python tools/build_web_try.py
python tools/build_web_try.py --out website/try
python tools/build_web_try.py --check
python -B -m unittest tools.test_build_web_try
cargo test -p fusion-web
cargo test --release -p fusion-web web_quality_matches_full_pack -- --ignored
```

环境脚本设置 `FUSION_WEB_TRY_DIR`，与 `CARGO_TARGET_DIR` 使用相同的 checkout 后缀。主目录用 `FUSION_IME_HOME/web-try/`，`work/<名字>` 下的副本用 `web-try-<名字>/`，linked worktree 用 `web-try-wt-<名字>/`。构建、`--check` 和完整词典对照测试都默认使用这个变量，变量未设置时使用 `FUSION_IME_HOME/web-try/`。可用 `--out DIR` 指定构建或检查目录，也可在加载环境脚本后设置 `FUSION_WEB_TRY_DIR`，让手动运行的对照测试读取指定产物。

`--check` 在找不到 `manifest.json` 时跳过端到端测试。清单版本不兼容，或文件大小、SHA-256 与清单不一致时，检查会报错并给出重建命令。也可以运行 `node tools/test_web_try.mjs DIR` 检查指定目录的 gzip 和原文件加载、候选门槛、下载进度、文件校验、按键期间的请求数、耗时和线性内存。

`fusion-cli web-dict FULL_DIR OUT_DIR [--people TSV]` 复用已编译词典的文件格式、词频和标注。人名表默认取编译该 CLI 的源码目录中的 `data/famous_people.tsv`，也可从任意工作目录用 `--people` 指定路径。网页构建脚本传入当前 checkout 的人名表路径。

中文优先保留 `data/zh_common_words.tsv` 中的正式词条（`alias` 行是删别名规则），再按词频保留最多 18.5 万个词。有语料读音的人名参加词频配额。仅来自 Wikidata 的人名保留 25,000 个。同一 Wikidata 人物的英文完整姓名拼写和中文全拼相同时优先保留，随后按站点链接数、词频和原词 ID 排定。其他仅整串匹配的弱证据词只留「种果」，以保留 `zhongguo` 的前四候选。入选词保留全部读音和已有简拼索引。

英文人名拼写能完整切成全拼时，按 Wikidata 人物编号核对中文词表。有同音中文写法时查该读音的写法是否留在包里，其余情况查同一人的其他中文写法。对应写法全部被裁掉时，网页构建也裁掉这条英文人名。

两个中文文件使用同一套连续词 ID 和重新计算的词表 CRC。二元模型的词对两端都须留在词表里，词二元计数至少为 2，旧字二元计数至少为 7，以保留影响「王菲」首选的计数。一元计数保留原值并重算总量，二元上下文总量按保留的词对重算。网页保留完整外来语映射、汉字读音和部首码，日语、混打和英语保留高频条目以及试打所需的日语词形。默认设置关闭上屏后联想，网页包省略两份可选的日英联想二元表。

分发使用 `build_web_try.py` 生成的包。它根据内嵌词典来源和 `data/sources.json` 检查可分发性，生成 v2 清单、`third-party-notices.txt`、同内容的 Markdown 声明及语料归因附件。清单记录 Wasm 和每份词典在原始、gzip 两种格式下的字节数与 SHA-256，以及词典种类、条目数和来源。

O08b 在 Windows、Node 26.3.0 的发布版实测中，`zh_lexicon.dict` 为 9,378,585 字节，八份词典共 20,701,839 字节（gzip 共 8,230,965 字节）。中文词表上限为 12 MB，其他单份词典上限为 20 MB，八份总上限为 22 MB。35 条验收输入包含完整词典候选对照，另有原生测试核验网页二元模型实际参与整句解码。

## JS 接口

```js
import { FusionWeb } from "./fusion-web.js";

const ime = await FusionWeb.load({
  base: "try/",
  scheme: "quanpin",
  onProgress({ loadedBytes, totalBytes, file }) {
    // file 为当前词典文件名，初始事件为 null。
  },
});

ime.setContext("光标前已经上屏的文字");
const view = ime.key("x");
```

`base` 相对于网页地址。同时最多下载四个文件，下载完后逐份将词典写入 Wasm。进度只统计词典的实际下载字节，有 `DecompressionStream` 时按 gzip 字节计算，其他情况下按原文件字节计算。加载时校验解压后的字节数，有 Web Crypto 时同时校验 SHA-256。所有实例方法同步返回视图，参数非法或加载失败时抛出错误。

| 方法 | 行为 |
|---|---|
| `key(key)` | 接收可打印 ASCII 或浏览器的 `Backspace`、`Escape`、`Enter`、`Tab`、`PageUp`、`PageDown`、方向键名。空格用 `" "`。仅在 `handled` 为真时由试用台接管该键。组合键及浏览器原生组字事件由调用端过滤。 |
| `select(index)` | 选择当前页从 1 开始的候选序号。 |
| `page(delta)` | `-1` 上一页，`1` 下一页。 |
| `clear()` | 清除组字和强制语言状态，光标或焦点变化时可调用。 |
| `setScheme(scheme)` | 切换 `quanpin`、`xiaohe`、`weiruan`，重算当前组字。三种语言和自动纠错默认全开。 |
| `setContext(text)` | 更新后续操作的前文。输入是组字区起点前的文字，空闲时是光标前的文字，取末尾 256 个 Unicode 字符。 |

| 视图字段 | 含义 |
|---|---|
| `handled`, `commit` | 该键是否被会话接管，以及本次上屏的文字。 |
| `composition`, `selected`, `remaining`, `reading`, `compositionFull` | 完整组字显示、已选前缀、剩余原始按键、剩余按键的显示读音、是否达到输入长度上限。 |
| `candidates` | 当前页列表。每项有 `index`、`text`、`language`、`source`、`note` 和 `noteKind`。后两项无注释时是 `null`，类型为 `kana` 或 `loanword`。 |
| `page`, `hasPrevious`, `hasNext` | 从 1 开始的页码及可翻页状态。 |
| `forcedLanguage` | `zh`、`ja`、`en` 或 `null`（自动）。 |

## Wasm ABI

导出 `memory`、`alloc(len)`、`dealloc()`、`load_dict(kind)`、`call()`、`result_len()`。长度为字节数，地址是 Wasm 线性内存偏移。

1. 用 `alloc` 分配唯一的输入缓冲区。失败返回 0。把字节写入缓冲区后调用 `load_dict` 或 `call`，该调用会接管输入缓冲区。未提交的缓冲区可用 `dealloc` 放弃。
2. `load_dict(kind)` 接收清单中的 `Kind` 数字 ID。核验文件格式、校验和和种类，成功时返回 `{"ok":true}`。装齐 8 份必需词典后发送 `init`。
3. `call()` 读取 UTF-8 JSON，包含 `now_ms`（Unix 毫秒时间戳）和 `op`。操作为 `init`（`scheme`）、`key`（`key`）、`select`（`index`）、`page`（`delta`）、`clear`、`set_scheme`（`scheme`）、`set_context`（`text`）。
4. 两个调用返回 UTF-8 JSON 的地址，长度由 `result_len()` 提供。须在下一次调用覆盖结果前读完。错误返回 `{"error":"..."}`。内存增长后重新使用 `memory.buffer` 获取视图。
