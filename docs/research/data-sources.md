# 融合输入法数据源调研

核对日期为 2026-12-07。清单中的 `primary` 指 T05 优先验证或处理的数据源。手机端发布用的选择见表和末节。[机器可读清单](../../data/sources.json)

## 对比与推荐

体积使用十进制 MB，下载量按列出的数据文件计算，解压量为原始内容。可以放进仓库的判断指许可证允许的、符合项目体积要求的小样例。App 一栏按数据本身的许可和项目预期的 App Store 分发条件判断，评测语料留在开发端。

| 需求及顺位 | 快照或版本 | 下载 → 解压 | 原始条目 | 放进开源仓库 | 打包进 App |
|---|---|---:|---:|---|---|
| 1 首选 AOSP PinyinIME | `256dc3e`，2009-09-29 | 4.76 → 3.57 MB | 65,105 行 | 可，保留 Apache 2.0 许可及声明 | 可，保留许可、版权和适用的 NOTICE，标明改动 |
| 1 备选 雾凇拼音 base + 8105 | `75e6572` | 16.74 → 16.74 MB | 543,012 + 8,757 行 | 默认仅列链接。再分发前须逐源核对，数据按 GPL 3.0 单独标示并履行义务 | 默认不内置。仅本地作对照 |
| 2 首选 Tatoeba 普通话 | 2026-12-05 | 1.26 → 4.26 MB | 89,381 句 | 可，保留原作者、句子链接及许可 | 可，保留统计来源、署名及许可；发布裁剪统计 |
| 2 备选 中文维基新闻 | 2026-12-01 | 33.82 → 199.91 MB | 18,708 个非空、非重定向主空间页面 | 可，限核对过来源的文本或统计，保留署名及修改说明 | 可，保留署名、页面出处和处理说明；发布裁剪统计 |
| 3 首选 SudachiDict Small | `v20260723` V0 CSV | 13.64 → 103.45 MB | 765,649 行 | 可，保留 Apache 2.0 和 UniDic 来源声明 | 可，附 `LEGAL` 和许可证，标明裁剪等改动 |
| 3 备选 UniDic for MeCab | 2.1.2 | 140.52 → 641.03 MB，所需 CSV 125.38 MB | 756,463 行 | 可，按三选一中的 BSD 保留声明 | 可，按 BSD 将版权、条件和免责声明随包提供 |
| 4 首选 Unihan 读音 | 17.0.0 | 8.52 → 42.50 MB，所需文本 8.84 MB | 44,348 条 `kMandarin` | 可，附 Unicode 3.0 许可和版权声明 | 可，附许可和版权声明 |
| 4 备选 KANJIDIC2 | 2026-12-07 | 1.49 → 15.64 MB | 13,108 字，12,506 字带普通话读音 | 可，若发布提取表，须独立标为 CC BY-SA 4.0 并遵守 EDRDG 声明 | 暂作离线核对。App 分发须满足 EDRDG 和 CC BY-SA 的下游权利条件 |
| 5 首选 OpenCC JPVariants + TSCharacters | `ver.1.1.9` | 37.59 → 37.59 KB | 369 + 4,113 行 | 可，保留 Apache 2.0 许可及上游声明 | 可，附许可和适用声明，注明所做变换 |
| 5 备选 Unihan 异体字 | 17.0.0 | 共用 8.52 → 42.50 MB，所需文本 0.68 MB | 简繁属性合计 13,404 行 | 可，附 Unicode 3.0 许可和版权声明 | 可，同仓库条件 |
| 6 首选 JMdict 日英版 | 2026-12-07 | 10.64 → 63.43 MB | 219,426 个词条，6,245 个含来源标注 | 可，提取表须保持 CC BY-SA 4.0、注明出处及修改，并遵守 EDRDG 声明 | 暂作离线对照。满足 EDRDG 和 CC BY-SA 的分发条件后可用，首版随包采用 WOLD |
| 6 备选 WOLD 日语 | 2009 数据，CLDF v4.0 | 15.73 → 67.35 MB，两个主 CSV 合计 19.14 MB | 2,131 个日语词形，973 条来源关系 | 可，附 CC BY 4.0 及数据集和日语作者署名 | 可，附同样的署名、许可及裁剪说明 |
| 7 首选 Tatoeba 英语词频 | 2026-12-05 | 24.97 → 109.02 MB | 2,042,529 句，词表随过滤规则生成 | 可，发布带来源和署名的词频小样 | 可，附来源、署名和统计口径，发布裁剪词表 |
| 7 备选 FrequencyWords en_50k | OpenSubtitles 2018，`525f9b5` | 0.62 → 0.62 MB | 50,000 行 | 可，数据单独标为 CC BY-SA 4.0，保留归因及修订说明 | 暂作离线对照。采用时须保持同许可及下游复制、修改、分享权 |
| 8 首选 FLORES-200 | 2022-07-14 发布包 | 25.59 → 79.71 MB，所需三语 0.83 MB | dev 997 组，devtest 1,012 组 | 可，单独按 CC BY-SA 4.0 署名，保留许可并标明变更 | 仅用于 T09。随包分发须满足 CC BY-SA 下游权利条件 |
| 8 备选 Tatoeba 中、日、英 | 2026-12-05 | 29.65 → 129.84 MB | 89,381 / 249,021 / 2,042,529 句 | 可，按句子许可保留来源和署名 | 许可允许，按对应条款归因。评测集留在开发端 |
| 9 首选 Unihan 部首 | 17.0.0 | 共用 8.52 → 42.50 MB，所需文本 13.35 MB | 102,998 条 `kRSUnicode` | 可，附 Unicode 3.0 许可和版权声明 | 可，随包提供许可，并注明本项目的取码规则 |
| 9 备选 CJKVI IDS | `86b4d16` | 2.16 → 2.16 MB | 88,937 行 | 可按所继承的 GPL 条款单独分发，小样保留版权和许可 | 默认不内置，供离线拆分对照 |

## 格式与取舍

以下示例中的列裁剪、语料缩写和构造记录均有标记。完整源文件仅在项目外缓存。Unihan 的 3 个用途共用一个 zip。Tatoeba 的三语下载会复用需求 2 和 7 的文件。

### 1 中文词条、拼音与词频

**AOSP PinyinIME。** 对 Gitiles 返回体先做 Base64 解码，再按 BOM 读 UTF-16。按空白分列，依次为词条、频率、GBK 标记、逐字拼音。权重和读音已经配对，上手快。旧词频及约六万条的规模限制了新词和长词覆盖。解码后与 Qt 的同名原表逐字节相同。Qt 的第三方声明将该原表列为 Apache 2.0。[AOSP 数据](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/256dc3edea464afb7696d807791cd12ac2be3c2b/jni/data/rawdict_utf16_65105_freq.txt) · [上游构建代码](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/256dc3edea464afb7696d807791cd12ac2be3c2b/jni/share/dictbuilder.cpp) · [Qt 原表](https://raw.githubusercontent.com/qt/qtvirtualkeyboard/dev/src/plugins/pinyin/3rdparty/pinyin/data/rawdict_utf16_65105_freq.txt) · [Qt 第三方归因](https://doc.qt.io/QtForMCUs/quickultralite-attribution-pinyin.html) · [AOSP 许可说明](https://source.android.com/docs/setup/contribute/licenses)

```text
鼥 0.750684002197 1 ba
釛 0.781224156844 1 ba
軷 0.9691786136 1 ba
```

**雾凇拼音。** YAML 表头之后为 TSV。两表行数包含多音字等重复词面。拼音校订和现代词汇是优势。上游列出 Rime、清华及其他来源，GPL 根文件和各数据来源的条款都要核对，权重也有人工调整。用于本地候选覆盖对照。[词表与来源](https://github.com/iDvel/rime-ice/tree/75e6572/cn_dicts) · [上游说明](https://github.com/iDvel/rime-ice/blob/75e6572/README.md) · [许可证](https://github.com/iDvel/rime-ice/blob/75e6572/LICENSE)

```text
啊啊	a a	27365
啊啊啊	a a a	9820
啊啊啊啊	a a a a	9820
```

### 2 中文整句

**Tatoeba 普通话。** 语言码用 `cmn`，正文中简繁都有。建议 T05 做统一分词并保留句界，统计 `前词 → 后词 → 次数`，裁剪低频后回退到需求 1 词频。原始快照中 CC0 专用导出只有 1 条普通话，主方案采用带署名的常规导出。优势是短句贴近日常表达。劣势是语料偏小，含翻译、重复表达及字形混用。下列为三行原样抽样。[普通话导出](https://downloads.tatoeba.org/exports/per_language/cmn/cmn_sentences.tsv.bz2) · [字段和署名数据下载](https://tatoeba.org/en/downloads) · [使用条款](https://tatoeba.org/en/terms_of_use)

```text
1	cmn	我們試試看！
2	cmn	我该去睡觉了。
3	cmn	你在干什麼啊？
```

样例的 Tatoeba 许可为 CC BY 2.0 FR，详细导出中的署名分别为 sysko、fucongcong、sysko。[句 1](https://tatoeba.org/en/sentences/show/1) · [句 2](https://tatoeba.org/en/sentences/show/2) · [句 3](https://tatoeba.org/en/sentences/show/3)

**中文维基新闻。** XML 的 `page/ns`、`page/redirect` 和 `revision/text` 用于提取正文。测得主空间共 20,736 页，筛除重定向和空正文后有 18,708 页，仍要清除模板、引用、转载材料及页面残余标记。可补新闻和人名、地名的搭配，篇幅较长，和日常输入的风格不同。按站方 CC BY 4.0 说明保留维基新闻署名、文章 URL、修订号和修改说明，另外检查文章内个别素材的条款。下例是保留了字段结构的示意。[固定快照](https://dumps.wikimedia.org/zhwikinews/20261201/) · [中文维基新闻版权信息](https://zh.wikinews.org/wiki/Wikinews:版权信息)

```xml
<page><title>新闻标题</title><ns>0</ns><id>1</id>
<revision><id>2</id><text xml:space="preserve">新闻正文</text></revision>
</page>
```

### 3 日语词条、词性与活用

**SudachiDict Small。** 每条 19 列。开头是词面、左右上下文 ID、成本和用于索引的表记，随后六段词性中最后两段为活用型与活用形，再接读音、规范形、词典形 ID 等。成本可在日语内部做排序信号。CSV 含词形行，T05 应按词典形和读音建立索引，并识别哪些形已经存在，再决定补哪些组合。Small 覆盖基础词，专业和新词覆盖较弱。以下是实测列投影，省略上下文 ID 与词性中未用的列。[官方小词典](https://sudachi.s3.ap-northeast-1.amazonaws.com/sudachidict-raw/20260723/small_lex.zip) · [上游版本与说明](https://github.com/WorksApplications/SudachiDict/tree/v20260723) · [Apache 2.0 正文](https://github.com/WorksApplications/SudachiDict/blob/v20260723/LICENSE-2.0.txt) · [LEGAL 来源说明](https://github.com/WorksApplications/SudachiDict/blob/v20260723/LEGAL)

```text
うけたまわっ,12031,動詞,五段-ラ行,連用形-促音便,ウケタマワッ,承る,20137
たべ,9844,動詞,下一段-バ行,連用形-一般,タベ,食べる,88429
よみ,10462,動詞,五段-マ行,連用形-一般,ヨミ,読む,167066
```

**UniDic for MeCab。** 将词面、活用型、活用形、词元、词面读音按 CSV 列提取。优点是还区分词元、书写形和发音形。缺点是原始包的附加矩阵体积大，且与首选共享 UniDic 来源。只处理 `lex.csv`，无需在磁盘解开整个归档。以下是实测列投影。[国立国语研究所历史版本](https://clrd.ninjal.ac.jp/unidic/back_number.html#unidic_cwj) · [核对用数据包](https://lindera.dev/unidic-mecab-2.1.2.tar.gz) · [COPYING](https://github.com/lindera/unidic-mecab/blob/main/COPYING) · [BSD 正文](https://github.com/lindera/unidic-mecab/blob/main/BSD)

```text
うけたまわれ,動詞,五段-ラ行,仮定形-一般,承る,ウケタマワレ
うけたまわりゃ,動詞,五段-ラ行,仮定形-融合,承る,ウケタマワリャ
うけたまわろ,動詞,五段-ラ行,命令形,承る,ウケタマワロ
```

### 4 日语汉字普通话读音

**Unihan。** `kMandarin` 提供常用读音，部分码位另有大陆和台湾偏好。用 `kHanyuPinyin`（34,130 条）、`kXHC1983`（11,072 条）及 `kTGHZ2013`（8,105 条）补多音，记录来源与优先级后再去调、去重，保留 `ü` 的区别。生僻读音会提高歧义。日造字缺普通话读音时保留缺值，经确认的字形映射使用需求 5。以下为 `Unihan_Readings.txt` 原样行。[数据](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip) · [属性规范](https://www.unicode.org/reports/tr38/tr38-38.html) · [Unicode 许可证](https://www.unicode.org/license.txt)

```text
U+627F	kMandarin	chéng
U+6C17	kMandarin	qì
U+884C	kHanyuPinyin	20811.060:háng,xìng,xíng,hàng,héng
U+8AAD	kMandarin	dú
```

**KANJIDIC2。** `literal` 和 `r_type="pinyin"` 可直接查日本字形，带数字声调，适合对照和查漏。其覆盖为 JIS 字表子集，来源和授权另计。下例从实测 XML 保留单个读音的字段，省略其他标签。[数据](https://www.edrdg.org/pub/Nihongo/kanjidic2.xml.gz) · [字段说明](https://www.edrdg.org/kanjidic/kanjidic2_dtdh.html) · [EDRDG 许可](https://www.edrdg.org/edrdg/licence.html)

```xml
<literal>承</literal><reading r_type="pinyin">cheng2</reading>
<literal>気</literal><reading r_type="pinyin">qi4</reading>
<literal>読</literal><reading r_type="pinyin">du2</reading>
```

### 5 日本字形与中文简繁对应

**OpenCC。** 旧字是连接点。`JPVariants` 以传统字到日本字的方向记录，反查后用 `TSCharacters` 查简体。例如 `読 → 讀 → 读`、`気 → 氣 → 气`。覆盖明确的正体字和新字体转换，存在一对多，碰到多义或地区用字时应保留原字、边和来源。输出日语词时继续使用词典原表记。以下前两行为 JPVariants，后两行为 TSCharacters。[JPVariants](https://raw.githubusercontent.com/BYVoid/OpenCC/ver.1.1.9/data/dictionary/JPVariants.txt) · [TSCharacters](https://raw.githubusercontent.com/BYVoid/OpenCC/ver.1.1.9/data/dictionary/TSCharacters.txt) · [OpenCC 许可证](https://github.com/BYVoid/OpenCC/blob/ver.1.1.9/LICENSE)

```text
氣	気
讀	読
氣	气
讀	读
```

**Unihan。** `kSimplifiedVariant` 有 6,929 行，`kTraditionalVariant` 有 6,475 行，适合补简繁一对多映射。本快照的 `Unihan_Variants.txt` 中，`読`、`気` 没有相应的直接映射记录。语义异体和 Z 异体可供人工查证，自动合并容易破坏字义。以下为原样 TSV。[相同 Unihan 数据](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip) · [属性规范](https://www.unicode.org/reports/tr38/tr38-38.html) · [Unicode 许可证](https://www.unicode.org/license.txt)

```text
U+6C23	kSimplifiedVariant	U+6C14
U+8B80	kSimplifiedVariant	U+8BFB
U+8BFB	kTraditionalVariant	U+8B80
```

### 6 外来语原词和原语言

**JMdict 日英版。** 许可声明明确覆盖日文与英文部分。使用 `ent_seq`、表记与读音，并按义项保留 `lsource` 的语言、原词、`ls_type="part"` 和 `ls_wasei="y"`。DTD 的默认语言为英语，空原词、和制英语、多来源和缩略都要区别处理。实测有 6,356 个来源节点。例如 `アルバイト` 和 `パン` 有原词，和制的 `サラリーマン` 有专门标记。目标用例 `コンピューター` 对应表记的全词条可另外按释义匹配，不能假定有明示的来源标注，需审核高频缺项。下例是节点摘录。[数据文件](https://www.edrdg.org/pub/Nihongo/JMdict_e.gz) · [JMdict DTD](https://www.edrdg.org/jmdict/jmdict_dtd_h.html) · [EDRDG 许可](https://www.edrdg.org/edrdg/licence.html)

```xml
<lsource xml:lang="ger">Arbeit</lsource>
<lsource xml:lang="por">pão</lsource>
<lsource ls_wasei="y" xml:lang="eng">salaryman</lsource>
<lsource xml:lang="ger" ls_type="part">Wiener</lsource>
```

**WOLD。** 以 `forms.csv` 的 `ID` 关联 `borrowings.csv` 的 `Target_Form_ID`，从前者拿 `original_script`，从后者拿来源语言、原词及直接或间接关系。数据可分发，也记录来源确定性。实测 973 条来源关系中，原词非空且直接来自英语的有 123 条。能查到 `パン`，未查到 `コンピューター` 或 `アルバイト`。宜筛选现代片假名词，并针对缺项自建经核对的小表。下例投影自两份 CSV。[CLDF v4.0 与许可证](https://github.com/lexibank/wold/tree/v4.0#license) · [日语子库及 Mark Irwin 署名](https://wold.clld.org/vocabulary/21)

```csv
Japanese-5-25-1,オーブン,immediate,English,oven
Japanese-5-35-1,カップ,immediate,English,cup
Japanese-1-1-1,世界,immediate,Chinese,shìjiè
```

### 7 英文词表和词频

**Tatoeba 英语。** 用 `eng` 导出，从实际文本统计词频。T05 可折叠大小写计数，保留候选大小写以及词中撇号的处理口径，再过滤噪声，输出词与频数。优势是原始数据可追溯，便于按目标语域再裁剪。劣势是需要额外分词，词频会偏向翻译示例。更小的 CC0 导出中有码为 `eng` 的 41,516 条句子，整包 7.96 MB、解压 41.87 MB，英语部分 4.74 MB。下面是源 TSV 的三行原样抽样。[英语导出](https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences.tsv.bz2) · [下载与字段](https://tatoeba.org/en/downloads) · [使用条款](https://tatoeba.org/en/terms_of_use)

```text
1276	eng	Let's try something.
1277	eng	I have to go to sleep.
1280	eng	Today is June 18th and it is Muiriel's birthday!
```

样例的 Tatoeba 许可为 CC BY 2.0 FR，详细导出中的署名分别为 CK、vinhan、wuiwie。[句 1276](https://tatoeba.org/en/sentences/show/1276) · [句 1277](https://tatoeba.org/en/sentences/show/1277) · [句 1280](https://tatoeba.org/en/sentences/show/1280)

**FrequencyWords en_50k。** 已有词与频数两列，可立即导入，适合英文候选排序的独立对照。字幕偏口语，可能含语气词、台词转写和拼写噪声。项目的 MIT 条款用于代码，内容采用 CC BY-SA 4.0。下列为文件前三行。[固定数据文件](https://raw.githubusercontent.com/hermitdave/FrequencyWords/525f9b560de45753a5ea01069454e72e9aa541c6/content/2018/en/en_50k.txt) · [作者的数据许可证声明](https://github.com/hermitdave/FrequencyWords/blob/525f9b560de45753a5ea01069454e72e9aa541c6/README.md#license)

```text
you 28787591
i 27086011
the 22761659
```

### 8 三语评测语料

**FLORES-200。** 每门语言独立一个文件，行号用于对齐。固定取 `zho_Hans`、`jpn_Jpan`、`eng_Latn` 的 dev 和 devtest。两个切分共有 2,009 对齐组、6,027 个文本记录。优势是可做同内容分语种评测。局限是翻译腔、新闻和百科体裁偏多，中文生活化和三语混输仍需要 T09 自建用例。下例摘自 Meta FLORES-200 的三份 devtest 文件第 7 行，前缀是本文标示的文件名。[Meta 原始包](https://dl.fbaipublicfiles.com/nllb/flores200_dataset.tar.gz) · [原始数据说明](https://github.com/facebookresearch/flores) · [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)

```text
zho_Hans.devtest	他称，他制作了一个 WiFi 门铃。
jpn_Jpan.devtest	彼はWi-Fiで鳴るドアベルを作ったそうです。
eng_Latn.devtest	He built a WiFi door bell, he said.
```

**Tatoeba 中日英。** 三个语言导出文件可独立采样。翻译关系需要用 `links.tar.bz2` 的句子 ID 另外连接，三语文件行号没有对齐关系。日常短句适合补充评测，需留出句子 ID，并按归一化文本与需求 2、7 的训练输入去重。若用维基新闻做语言模型，还应对 FLORES 评测句做文本级检查。下例是三份 TSV 的格式摘录，三个 ID 分属独立句子。[三语导出和翻译链接说明](https://tatoeba.org/en/downloads) · [使用条款](https://tatoeba.org/en/terms_of_use)

```text
2	cmn	我该去睡觉了。
4702	jpn	何かしてみましょう。
1276	eng	Let's try something.
```

样例的 Tatoeba 许可为 CC BY 2.0 FR，详细导出中的署名分别为 fucongcong、mookeee、CK。[句 2](https://tatoeba.org/en/sentences/show/2) · [句 4702](https://tatoeba.org/en/sentences/show/4702) · [句 1276](https://tatoeba.org/en/sentences/show/1276)

### 9 部首、拆分和小鹤官方形码

**Unihan 部首。** `kRSUnicode` 位于 `Unihan_IRGSources.txt`，字段值由部首号和部外笔画数构成，号后撇号区分部首变体。可以按项目自定的部首名取首字母，兼顾 `167' → 钅 → 金 → J` 等对应。覆盖广，格式简单。它提供部首而非完整拆字，首字母有重码。以下为实测 TSV。[数据](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip) · [kRSUnicode 规范](https://www.unicode.org/reports/tr38/tr38-38.html#kRSUnicode) · [Unicode 许可证](https://www.unicode.org/license.txt)

```text
U+627F	kRSUnicode	64.4
U+8BFB	kRSUnicode	149'.8
U+94A5	kRSUnicode	167'.4
```

**CJKVI IDS。** `ids.txt` 提供整字与构件结构，补充了单个部首无法表达的左右、上下等拆分。源数据还含地区异形和非汉字条目，T05 对照时限定字符范围并解析来源标签。该文件由 CHISE 派生并继承其 GPL 条款。下例保留每行首列拆分表达式。[固定数据文件](https://raw.githubusercontent.com/cjkvi/cjkvi-ids/86b4d16159f0079437870408f0ca186e529015db/ids.txt) · [CJKVI 文件级许可](https://github.com/cjkvi/cjkvi-ids/tree/86b4d16159f0079437870408f0ca186e529015db#licenses) · [CHISE 许可证说明](https://github.com/chise/ids#license)

```text
U+4F11	休	⿰亻木
U+660E	明	⿰日月
U+94A5	钥	⿰钅月
```

**小鹤官方形码。** 小鹤官网《小鹤应用》在「小鹤音形」部分直接声明，尚无授权第三方内置发布的版本。小鹤音形手机定制文本码表文件头也有署名何海峰的《用户许可协议》，将该码表限于私人使用，限制修改和发布，商业使用须获授权。文件头通过第三方转载核对，当前官方发布包的文件级条款仍须以实际包为准。仓库和 App 均排除官方形码表及其提取表，个人从官方来源获取后依随附许可在本地导入。双拼键位使用项目既定的数据源。[小鹤官网《小鹤应用》原文](https://flypy.cc/help/yy.md) · [码表文件头协议转载](https://www.scribd.com/document/872325075/%E6%B5%8B%E8%AF%95) · [官网发布入口](https://flypy.cc/download/)

## 许可证执行要点

1. **宽松许可。** Apache 2.0 和 BSD 源应留存版权、许可和适用的 NOTICE，Apache 2.0 修改文件要注明变更。Unihan 原包使用 Unicode 3.0，随派生词典保留版权及许可。开放文本及词频统计按各自声明保留出处、署名和修改说明。
2. **Tatoeba 归因。** 常规句子用 CC BY 2.0 FR，明确标为 CC0 的句子适用 CC0 1.0。用句 ID 关联按语言的详细导出及必要的来源记录，保留署名、原句 URL、许可和修改说明。实测同一快照的三个详细文件多了用户名及日期字段，普通话 1.73 MB、日语 4.46 MB、英语 35.03 MB，可作署名起点。常规三列句子文件仅含 ID、语种和正文。构建统计表时保留可重建来源的清单，分发的词频或模型附归因入口。[Tatoeba 使用条款](https://tatoeba.org/en/terms_of_use) · [官方下载说明](https://tatoeba.org/en/downloads) · [普通话详细导出](https://downloads.tatoeba.org/exports/per_language/cmn/cmn_sentences_detailed.tsv.bz2) · [日语详细导出](https://downloads.tatoeba.org/exports/per_language/jpn/jpn_sentences_detailed.tsv.bz2) · [英语详细导出](https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences_detailed.tsv.bz2)
3. **CC BY-SA。** 有许可的词典可商用。分发改编数据时保留归因、许可与变更信息，将同许可的数据单独标识，并保障接收者能行使许可权利。EDRDG 明示软件代码可独立许可，同时要求 App 在可从菜单到达的来源页署名、提供链接，并建立定期更新流程。App Store 上还须检查发行条款及技术措施是否限制对数据的下游使用。默认使用可单独许可的宽松许可数据随包分发。[EDRDG 许可](https://www.edrdg.org/edrdg/licence.html) · [CC BY-SA 4.0 第 2–4 节](https://creativecommons.org/licenses/by-sa/4.0/legalcode.en) · [Apple 审核指南 5.2.1](https://developer.apple.com/app-store/review/guidelines/#intellectual-property) · [Apple 标准 EULA](https://www.apple.com/legal/internet-services/itunes/dev/stdeula/)
4. **GPL 与 LGPL。** 雾凇和 CJKVI 的 GPL 数据改编分发须维持相应许可，核查对应源码或数据源、版权及禁止附加限制等要求。App Store 的分发及再分发权利需结合实际包与条款评估，首版不将 GPL 对照数据编进安装包。若今后考虑额外的 LGPL 词库，应核对版本、数据是否明确涵盖在内及适用的修改和替换义务。此清单的 UniDic 选择其 BSD 授权。[GPL-3.0 第 6、10 节](https://www.gnu.org/licenses/gpl-3.0.html) · [LGPL-3.0](https://www.gnu.org/licenses/lgpl-3.0.html) · [UniDic COPYING](https://github.com/lindera/unidic-mecab/blob/main/COPYING)

## 手机端体积估算

> 2026-12-07 规划者注：用户说体积几百 MB 以内都可以（见关键问题与决策第 12 条），下面的预算不再是上限，只作参考。T06 实际做出的七份完整词典共 31.8 MB。

以下是 T05/T06 的裁剪预算，未生成二进制词典。按紧凑词池、共享读音或前缀、定宽权重与可直接寻址的索引估算。

| 离线组件 | 估算依据 | 资源体积 |
|---|---|---:|
| 中文词条与拼音索引 | 约 6.5 万词形，词面与权重约 18–30 字节/条，再加拼音索引 | 1.5–3 MB |
| 中文二元模型 | 约 15–40 万组，词 ID 与量化权重约 6–8 字节/组，再加索引 | 1–4 MB |
| 日语词条、读音、活用及混打索引 | 约 8–15 万常用词形，主体约 28–44 字节/条，再加混打键和活用开销 | 4–12 MB |
| 英文前缀与词频 | 约 3–5 万词，前缀共享和量化权重 | 0.4–1.5 MB |
| 部首、常用字音、字形映射及外来语表 | 按收录字词裁剪字段和条目 | 0.3–1 MB |
| **合计** | 三语默认资源预算，独立评测数据与原始归档留在构建端 | **约 7–22 MB** |

这一区间是随包磁盘资源量，iOS 扩展的运行内存要另测。建议用共享映射或按语言、前缀分块读取，限制热缓存，实机分别量冷启峰值和多语言连续输入的驻留内存。活用与多音混打索引的条目放大率，是体积区间最大的变量。

格式、样本和条目用 Python 3.12 标准库在 `FUSION_IME_HOME/raw/t01/` 中核对。超过 500 MB 的单文件直接跳过，例如 Kaikki 英语版维基词典的完整压缩导出约 2.9 GB。UniDic 的 641.03 MB 是归档内文件的解压总量，压缩下载为 140.52 MB，核对时仅流式读取。[Kaikki 下载说明](https://kaikki.org/dictionary/rawdata.html)
