# 融合输入法第三方声明

由 `python tools/build_notices.py` 生成。

Copyright (c) 2026 timqian1998（融合输入法项目所有者）。
项目开源版本采用 GPL-3.0-only。GPL 正文见 [LICENSE](LICENSE)。
第三方组件分别适用下文所列许可。

## Rust 二进制依赖

macOS 对应 arm64 的 `fusion-ffi` 静态库。Windows 对应 x64 的 `fusion_tsf.dll` 与 `fusion-settings.exe`。表中列出目标二进制的普通依赖。

| crate | 版本 | Cargo 声明 | 采用许可 | 平台 |
| --- | --- | --- | --- | --- |
| cfg-if | 1.0.4 | MIT OR Apache-2.0 | MIT | macOS、Windows |
| encoding_rs | 0.8.35 | (Apache-2.0 OR MIT) AND BSD-3-Clause | BSD-3-Clause AND MIT | macOS、Windows |
| itoa | 1.0.19 | MIT OR Apache-2.0 | MIT | macOS、Windows |
| libc | 0.2.180 | MIT OR Apache-2.0 | MIT | macOS |
| memchr | 2.8.4 | Unlicense OR MIT | MIT | macOS、Windows |
| memmap2 | 0.9.11 | MIT OR Apache-2.0 | MIT | macOS、Windows |
| serde | 1.0.229 | MIT OR Apache-2.0 | MIT | macOS、Windows |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | MIT | macOS、Windows |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | MIT | macOS、Windows |
| windows | 0.62.2 | MIT OR Apache-2.0 | MIT | Windows |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 | MIT | Windows |
| windows-core | 0.62.2 | MIT OR Apache-2.0 | MIT | Windows |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | MIT | Windows |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | MIT | Windows |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 | MIT | Windows |
| windows-result | 0.4.1 | MIT OR Apache-2.0 | MIT | Windows |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 | MIT | Windows |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 | MIT | Windows |
| zmij | 1.0.23 | MIT | MIT | macOS、Windows |

**cfg-if 1.0.4**

````text
Copyright (c) 2014 Alex Crichton
````


**encoding_rs 0.8.35**

````text
Copyright Mozilla Foundation
````


**encoding_rs 0.8.35 · COPYRIGHT**

````text
encoding_rs is copyright Mozilla Foundation.

Licensed under the Apache License, Version 2.0
<LICENSE-APACHE or
https://www.apache.org/licenses/LICENSE-2.0> or the MIT
license <LICENSE-MIT or https://opensource.org/licenses/MIT>,
at your option. All files in the project carrying such
notice may not be copied, modified, or distributed except
according to those terms.

This crate includes data derived from the data files supplied
with the WHATWG Encoding Standard, which, when incorporated into
source code, are licensed under the BSD 3-Clause License
<LICENSE-WHATWG>.

Test code within encoding_rs is dedicated to the Public Domain when so
designated (see the individual files for PD/CC0-dedicated sections).
````


**libc 0.2.180**

````text
Copyright (c) 2014-2020 The Rust Project Developers
````


**memchr 2.8.4**

````text
Copyright (c) 2015 Andrew Gallant
````


**memmap2 0.9.11**

````text
Copyright (c) 2020 Yevhenii Reizner
Copyright (c) 2015 Dan Burkert
````


**windows 0.62.2**

````text
Copyright (c) Microsoft Corporation.
````


**windows-collections 0.3.2**

````text
Copyright (c) Microsoft Corporation.
````


**windows-core 0.62.2**

````text
Copyright (c) Microsoft Corporation.
````


**windows-future 0.3.2**

````text
Copyright (c) Microsoft Corporation.
````


**windows-link 0.2.1**

````text
Copyright (c) Microsoft Corporation.
````


**windows-numerics 0.3.1**

````text
Copyright (c) Microsoft Corporation.
````


**windows-result 0.4.1**

````text
Copyright (c) Microsoft Corporation.
````


**windows-strings 0.5.1**

````text
Copyright (c) Microsoft Corporation.
````


**windows-threading 0.2.1**

````text
Copyright (c) Microsoft Corporation.
````


### BSD-3-Clause

适用于 encoding_rs 0.8.35。

````text
Copyright © WHATWG (Apple, Google, Mozilla, Microsoft).

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
````


### MIT

适用于 cfg-if 1.0.4、encoding_rs 0.8.35、itoa 1.0.19、libc 0.2.180、memchr 2.8.4、memmap2 0.9.11、serde 1.0.229、serde_core 1.0.229、serde_json 1.0.157、windows 0.62.2、windows-collections 0.3.2、windows-core 0.62.2、windows-future 0.3.2、windows-link 0.2.1、windows-numerics 0.3.1、windows-result 0.4.1、windows-strings 0.5.1、windows-threading 0.2.1、zmij 1.0.23。

````text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
````

## 应用图标

「融」字字形取自 Adobe 思源黑体简体中文（Source Han Sans SC 2.005R）。
© 2014–2025 Adobe，SIL Open Font License 1.1。应用仅分发图标成品，字体文件没有打包。
[上游许可](https://github.com/adobe-fonts/source-han-sans/blob/2.005R/LICENSE.txt)

## 正式词典数据

来源取自 10 份正式词典内嵌的构建元数据。下列文件名省略 `.dict` 后缀。

### AISHELL-1 普通话转写文本

- 来源 ID 与版本 · `aishell-1-transcript` · 2017 年 AISHELL-1 转写 v0.8；发布方镜像 bbe295d530192a4cd41644b711c9aecd087df653
- 许可证 · Apache-2.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://huggingface.co/datasets/AISHELL/AISHELL-1/resolve/bbe295d530192a4cd41644b711c9aecd087df653/data_aishell/transcript/aishell_transcript_v0.8.txt)
- [上游许可与声明](https://openslr.org/33/)
- AISHELL-1 由 Beijing Shell Shell Technology Co., Ltd. 发布。使用其转写做词频和二元统计。
- 北京希尔贝壳科技有限公司发布的财经、科技、体育、娱乐和新闻朗读材料。使用 141,600 行转写，去重后作词频与重新分词的二元统计。归因 Bu、Du、Na、Wu、Zheng（2017，https://arxiv.org/abs/1709.05522）。同包 CC-CEDICT 派生发音表不使用。

### AOSP PinyinIME rawdict

- 来源 ID 与版本 · `aosp-pinyinime` · 256dc3edea464afb7696d807791cd12ac2be3c2b
- 许可证 · Apache-2.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/256dc3edea464afb7696d807791cd12ac2be3c2b/jni/data/rawdict_utf16_65105_freq.txt?format=TEXT)
- [上游许可与声明](https://doc.qt.io/QtForMCUs/quickultralite-attribution-pinyin.html)
- Copyright (c) 2009, The Android Open Source Project。词表转成 UTF-8，统一拼音和权重。
- 65,105 条，解码后 3,570,346 字节。保留 Apache 许可、版权及适用声明。词频较旧，适合作为原型起点。

### Hugging Face FineWeb-2 普通话汉字网页语料

- 来源 ID 与版本 · `fineweb-2-cmn-hani` · v2.1.1 · af9c13333eb981300149d5ca60a8e9d659b276b9
- 许可证 · ODC-BY-1.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://huggingface.co/datasets/HuggingFaceFW/fineweb-2/tree/af9c13333eb981300149d5ca60a8e9d659b276b9/data/cmn_Hani)
- [上游许可与声明](https://opendatacommons.org/licenses/by/1-0/)
- 数据由 Hugging Face 发布，出处为 Guilherme Penedo 等，FineWeb2: One Pipeline to Scale Them All (2025)，底层抓取来自 Common Crawl（https://commoncrawl.org/terms-of-use）。词典使用经审核的词形、聚合词频和相邻词的聚合计数，网页文本及链接未随词典分发。T81c 在相同版本和行组种子下扩大分片样本，使用切词后的词级统计。

### 融合输入法自编日语国字混打读音

- 来源 ID 与版本 · `fusion-ime-ja-kanji-extra-readings` · T44
- 许可证 · GPL-3.0-only（项目自编，随项目授权）
- 词典 · ja_kanji_mandarin, ja_mixed
- [来源](data/ja_kanji_extra_readings.tsv)
- [上游许可与声明](LICENSE)
- 项目自编，版权归项目所有者。为日语混打补充按字形输入的常用读音，保留原有读音。

### 融合输入法自编常用词复核表

- 来源 ID 与版本 · `fusion-ime-zh-common-words` · T72
- 许可证 · 项目自有数据
- 词典 · zh_bigram, zh_lexicon
- [来源](data/zh_common_words.tsv)
- [上游许可与声明](LICENSE)
- 项目按现代汉语词义和读音自编，版权归项目所有者。仅补充审核过的词和读音，或处理同音普通词与截短姓名。

### 融合输入法日常用语及同音对复核

- 来源 ID 与版本 · `fusion-ime-zh-daily-words` · 2026-12-13
- 许可证 · 项目自有数据
- 词典 · zh_bigram, zh_lexicon
- [来源](data/zh_daily_words.tsv)
- [上游许可与声明](LICENSE)
- T81 自编，按 T80 中文主表去重。data/zh_daily_homophones.tsv 记录同音词权重复核。T81c 自编场景词和确认恢复的 T81 条目见 data/zh_debris_words.tsv。

### 融合输入法自编中文网络用语词表

- 来源 ID 与版本 · `fusion-ime-zh-internet-words` · 2026-12-08
- 许可证 · 项目自有数据
- 词典 · zh_bigram, zh_lexicon
- [来源](data/zh_internet_words.tsv)
- [上游许可与声明](LICENSE)
- T05g 按语境自编，年份为代表性使用年份，频率档为编辑估计。拼音采用现有中文词库和宽松许可的 mozillazg 拼音表辅助校订。T05i 为常用缩写补充项目自编的中文展开；有展开的直接输入条目在拼音列记录展开的读音。引擎内置字母及字母数字缩写，按整串匹配。直接输入条目不进入拼音词典。

### 融合输入法自编在日生活中文词表

- 来源 ID 与版本 · `fusion-ime-zh-japan-life-words` · T56
- 许可证 · 项目自有数据
- 词典 · zh_bigram, zh_lexicon
- [来源](tools/data/zh_japan_life_words.tsv)
- [上游许可与声明](LICENSE)
- 词表及校音例外由项目自编，版权归项目所有者。读音使用现有普通话拼音数据，词频参考已锁定的中文 Tatoeba 和维基新闻语料，只使用汇总词次。

### 融合输入法日本地名中文词表及自编对照

- 来源 ID 与版本 · `fusion-ime-zh-japan-places` · T05h
- 许可证 · 项目自有数据（自编部分）
- 词典 · zh_bigram, zh_lexicon
- [来源](data/zh_japan_places.tsv)
- [上游许可与声明](LICENSE)
- 词表包含项目自编条目及 SudachiDict Core v20260723 地名选录。项目在 tools/data/zh_japan_place_overrides.tsv 自编常用写法及拼音。逐字简化使用 OpenCC ver.1.1.9，行政区划核对使用日本总务省全国地方公共团体代码，语料证据沿用 T05f 的 Tatoeba 日语词频。只保留名称和汇总计数。

### 融合输入法自编中文日常句

- 来源 ID 与版本 · `fusion-ime-zh-modern-sentences` · T05d
- 许可证 · 项目自有数据
- 词典 · zh_bigram, zh_lexicon
- [来源](tools/data/zh_modern_sentences.txt)
- 项目自行编写的日常用例和已标注词面。用于补充现代日常词与小样本搭配，词频统计及二元评测时可识别此来源。

### 融合输入法自编现代中文常用词回归集

- 来源 ID 与版本 · `fusion-ime-zh-modern-words` · T62
- 许可证 · 项目自有数据
- 词典 · zh_bigram, zh_lexicon
- [来源](data/zh_modern_words.tsv)
- [上游许可与声明](LICENSE)
- 本项目自编，版权归项目所有者。用于测试现代描述词和生活用语，并为中文主词典补充缺少的词与读音。补词权重由项目设定。

### Google Books Ngram Viewer 简体中文 1-gram

- 来源 ID 与版本 · `googlebooks-chi-sim-unigrams` · 20200217（Chinese 2019）
- 许可证 · CC-BY-3.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://storage.googleapis.com/books/ngrams/books/20200217/chi_sim/1-00000-of-00001.gz)
- [上游许可与声明](https://creativecommons.org/licenses/by/3.0/)
- 来源 Google Books Ngram Viewer。官方导出及许可声明：https://storage.googleapis.com/books/ngrams/books/20200217/chi_sim/chi_sim-1-ngrams_exports.html 。取 1990–2019 年无词性标签的 2–4 字词元，累计词次和卷次，与宽松许可中文词表交叉验证并转换为输入法词频。App 不随包分发原始数据。

### jieba 默认词频表

- 来源 ID 与版本 · `jieba-dict` · v0.42.1
- 许可证 · MIT
- 词典 · zh_bigram, zh_lexicon
- [来源](https://raw.githubusercontent.com/fxsjy/jieba/v0.42.1/jieba/dict.txt)
- [上游许可与声明](https://raw.githubusercontent.com/fxsjy/jieba/v0.42.1/LICENSE)
- Copyright (c) 2013 Sun Junyi。合并词形和词频。
- 评估作 AOSP 补充。

### 日本总务省全国地方公共团体代码

- 来源 ID 与版本 · `mic-municipality-codes` · 2024-01-01
- 许可证 · 公共数据利用规约 1.0（可按 CC BY 4.0 使用）
- 词典 · zh_bigram, zh_lexicon
- [来源](https://www.soumu.go.jp/main_content/000925835.xlsx)
- [上游许可与声明](https://www.soumu.go.jp/menu_kyotsuu/policy/tyosaku.html#tyosakuken)
- 出典：総務省「全国地方公共団体コード」（https://www.soumu.go.jp/denshijiti/code.html）。项目用名称和假名筛选日本地名，标注区划类别并派生简体中文写法，不随包分发工作簿。

### phrase-pinyin-data 基础词组表

- 来源 ID 与版本 · `mozillazg-phrase-pinyin-data` · v0.19.0
- 许可证 · MIT
- 词典 · zh_bigram, zh_lexicon
- [来源](https://raw.githubusercontent.com/mozillazg/phrase-pinyin-data/v0.19.0/pinyin.txt)
- [上游许可与声明](https://raw.githubusercontent.com/mozillazg/phrase-pinyin-data/v0.19.0/LICENSE)
- Copyright (c) 2017 mozillazg。使用并规范化短语读音。
- 只处理基础 pinyin.txt。合并的 large_pinyin.txt 包含分开授权的来源。

### pinyin-data 独立 kMandarin 表

- 来源 ID 与版本 · `mozillazg-pinyin-data` · v0.15.0，Unihan 16.0.0
- 许可证 · MIT AND Unicode-3.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://raw.githubusercontent.com/mozillazg/pinyin-data/v0.15.0/kMandarin.txt)
- [上游许可与声明](https://raw.githubusercontent.com/mozillazg/pinyin-data/v0.15.0/LICENSE)
- Copyright (c) 2016 mozillazg。使用并规范化普通话字符读音。
- 保留 MIT 和原始 Unicode 声明。只用独立 kMandarin.txt。

### OpenCC JPVariants 与 TSCharacters

- 来源 ID 与版本 · `opencc-japanese-variants` · ver.1.1.9
- 许可证 · Apache-2.0
- 词典 · ja_kanji_mandarin, ja_mixed, zh_bigram, zh_lexicon
- [来源](https://github.com/BYVoid/OpenCC/tree/ver.1.1.9/data/dictionary)
- [上游许可与声明](https://github.com/BYVoid/OpenCC/blob/ver.1.1.9/LICENSE)
- Open Chinese Convert（OpenCC）及其贡献者。使用 JPVariants 和 TSCharacters 生成字形映射。
- 分别 369、4,113 行，JPVariants 反查到共同旧字后接 TSCharacters。保留一对多和原日文写法。

### SudachiDict Core 增量源词表

- 来源 ID 与版本 · `sudachidict-core` · v20260723，V0 源词表
- 许可证 · Apache-2.0；保留 NEologd 来源声明
- 词典 · ja_bigram, ja_kanji_mandarin, ja_lexicon, ja_mixed, zh_bigram, zh_lexicon
- [来源](https://sudachi.s3.ap-northeast-1.amazonaws.com/sudachidict-raw/20260723/core_lex.zip)
- [上游许可与声明](https://github.com/WorksApplications/SudachiDict/blob/v20260723/LEGAL)
- 按上游顺序接在同版 Small 原始 CSV 之后，词典形 ID 引用两份 CSV 的合并行号。含 スマホ、スマートフォン。

### SudachiDict Small 源词表

- 来源 ID 与版本 · `sudachidict-small` · v20260723，V0 源词表
- 许可证 · Apache-2.0；保留 UniDic BSD 来源声明
- 词典 · ja_bigram, ja_kanji_mandarin, ja_lexicon, ja_mixed, zh_bigram, zh_lexicon
- [来源](https://sudachi.s3.ap-northeast-1.amazonaws.com/sudachidict-raw/20260723/small_lex.zip)
- [上游许可与声明](https://github.com/WorksApplications/SudachiDict/blob/v20260723/LEGAL)
- 765,649 行，解压 103,447,973 字节。词性第 5、6 段分别为活用型与活用形，按词典形归并。

### Tatoeba 普通话句子

- 来源 ID 与版本 · `tatoeba-cmn` · 2026-12-05 导出
- 许可证 · CC-BY-2.0-FR OR CC0-1.0，按句
- 词典 · zh_bigram, zh_lexicon
- [来源](https://downloads.tatoeba.org/exports/per_language/cmn/cmn_sentences.tsv.bz2)
- [上游许可与声明](https://tatoeba.org/en/terms_of_use)
- 89,381 句，解压 4,255,817 字节。需离线分词统计二元频数并保留来源及署名映射。CC0 导出仅有 1 条 cmn。

### Tatoeba 英语详细句子导出（离线统计词频和二元词频）

- 来源 ID 与版本 · `tatoeba-eng` · 2026-12-05 导出，2026-12-07 锁定详细版
- 许可证 · CC-BY-2.0-FR OR CC0-1.0，按句
- 词典 · en_bigram, en_words
- [来源](https://downloads.tatoeba.org/exports/per_language/eng/eng_sentences_detailed.tsv.bz2)
- [上游许可与声明](https://tatoeba.org/en/terms_of_use)
- T05 词频和 T18 英语二元统计。T18 保留训练句 ID 与作者的归因表，留出评测和原句在本地构建缓存。

### Tatoeba 日语详细句子导出（离线统计词频和二元词频）

- 来源 ID 与版本 · `tatoeba-jpn` · 2026-12-05 导出
- 许可证 · CC-BY-2.0-FR OR CC0-1.0，按句；含公有领域 Tanaka Corpus
- 词典 · ja_bigram, ja_lexicon, ja_mixed, zh_bigram, zh_lexicon
- [来源](https://downloads.tatoeba.org/exports/per_language/jpn/jpn_sentences_detailed.tsv.bz2)
- [上游许可与声明](https://tatoeba.org/en/downloads)
- T05c 日语词频与 T18 日语二元统计。向成品提供计数与排序值，并附署名和原句归因入口。

### 清华大学开放中文词库 THUOCL

- 来源 ID 与版本 · `thuocl` · 2018-11-21 提交 a30ce79d895d01ab5132a5c74c29703ff7efb4cc；所用词表发布于 2016–2017
- 许可证 · MIT
- 词典 · zh_bigram, zh_lexicon
- [来源](https://codeload.github.com/thunlp/THUOCL/zip/a30ce79d895d01ab5132a5c74c29703ff7efb4cc)
- [上游许可与声明](https://github.com/thunlp/THUOCL/blob/a30ce79d895d01ab5132a5c74c29703ff7efb4cc/LICENSE)
- Copyright (c) 2018 THUNLP。筛选词形并用于词频校准。
- 仅处理 IT、财经、汽车、饮食四张词表。IT 频数来自 2014–2016 CSDN，财经来自 2008–2016 新浪新闻，汽车和饮食来自搜狗语料。使用 THUNLP 发布的词和统计频数，保留 MIT 声明。

### Unicode CJKRadicals

- 来源 ID 与版本 · `unicode-cjk-radicals` · 17.0.0
- 许可证 · Unicode-3.0
- 词典 · radical_aux
- [来源](https://www.unicode.org/Public/17.0.0/ucd/CJKRadicals.txt)
- [上游许可与声明](https://www.unicode.org/license.txt)
- 配合 Unihan kRSUnicode 和 kMandarin 生成部首辅助码。

### UniDic for MeCab 外来语词元

- 来源 ID 与版本 · `unidic-loanwords` · 2.1.2
- 许可证 · BSD-3-Clause
- 词典 · loanwords
- [来源](https://lindera.dev/unidic-mecab-2.1.2.tar.gz)
- [上游许可与声明](https://github.com/lindera/unidic-mecab/blob/main/BSD)
- Copyright (c) 2011-2013, The UniDic Consortium。筛选外来语、合并表记并提取原词。
- App 随包首选。GPL、LGPL、BSD 三选一，采用归档内 BSD。WOLD 补充来源语言。

### Unicode Unihan 普通话读音

- 来源 ID 与版本 · `unihan-mandarin` · 17.0.0
- 许可证 · Unicode-3.0
- 词典 · ja_kanji_mandarin, ja_mixed, radical_aux, zh_bigram, zh_lexicon
- [来源](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip)
- [上游许可与声明](https://www.unicode.org/license.txt)
- 优先 kMandarin（44,348 条），补充 kHanyuPinyin、kXHC1983、kTGHZ2013。与需求 5、9 共用压缩包。

### Unicode Unihan kRSUnicode 部首笔画

- 来源 ID 与版本 · `unihan-radicals` · 17.0.0
- 许可证 · Unicode-3.0
- 词典 · radical_aux
- [来源](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip)
- [上游许可与声明](https://www.unicode.org/license.txt)
- 102,998 字，生成项目自定义部首辅助码，处理撇号表示的部首字形。与需求 4、5 共用压缩包。

### Wikidata 公众人物姓名与读音

- 来源 ID 与版本 · `wikidata-famous-people` · 2026-12-09
- 许可证 · CC0-1.0
- 词典 · en_words, ja_lexicon, ja_mixed, zh_bigram, zh_lexicon
- [来源](https://query-next.wikidata.org/sparql)
- [上游许可与声明](https://www.wikidata.org/wiki/Wikidata:Licensing)
- 使用 Wikidata 结构化标签、别名、P1814、P734、P735、P1559、P2125 和站点链接计数。缺少整名读音时，可用 Wikidata 与 SudachiDict 的姓、名读音拼接，再用人物的英文名或罗马字转写核对。回归集和留出集用于评测。原始分段响应位于 raw/wikidata-t66b 和 raw/wikidata-t66c。

### Wikidata 简体中文日常概念及作品标签

- 来源 ID 与版本 · `wikidata-zh-daily` · 2026-12-13
- 许可证 · CC0-1.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://www.wikidata.org/)
- [上游许可与声明](https://www.wikidata.org/wiki/Wikidata:Licensing)
- 只使用 Wikidata 结构化数据的中文标签及站点链接计数，选择通过类型、链接数和人工词形复核的词。

### World Loanword Database 日语子集

- 来源 ID 与版本 · `wold-japanese` · WOLD 2009，CLDF v4.0
- 许可证 · CC-BY-4.0
- 词典 · loanwords
- [来源](https://codeload.github.com/lexibank/wold/zip/refs/tags/v4.0)
- [上游许可与声明](https://github.com/lexibank/wold/tree/v4.0#license)
- Christopher K. Schmidt (2009), Japanese vocabulary，收录于 Martin Haspelmath 和 Uri Tadmor（编）的 World Loanword Database，Max Planck Institute for Evolutionary Anthropology, Leipzig。筛选直接借词关系并补注来源语言。
- 日语 2,131 个词形、973 条来源关系。直接借用关系用于补充 UniDic 的来源语言，保留 CC BY 4.0 署名。

### 中文维基新闻文章快照

- 来源 ID 与版本 · `zhwikinews-articles` · 2026-12-01
- 许可证 · CC-BY-4.0
- 词典 · zh_bigram, zh_lexicon
- [来源](https://dumps.wikimedia.org/zhwikinews/20261201/zhwikinews-20261201-pages-articles.xml.bz2)
- [上游许可与声明](https://zh.wikinews.org/wiki/Wikinews:版权信息)
- 中文维基新闻各原页贡献者。筛选已发布的文章并统计词频和词对。逐篇标题和修订号见归因附件。
- T05d 仅统计筛选后的已发表普通文章正文。保留维基新闻署名、原页及修订信息。2025-01-30 前的文字另有 CC BY 2.5 选项。

### 语料归因

逐句作者及逐篇修订索引见 [归因附件](third-party-attribution.zip)。Tatoeba 语料用于分词和频次统计。以 `sentence_id` 补全 `https://tatoeba.org/en/sentences/show/{sentence_id}` 可查询原句及署名。空作者字段沿用原快照，日语含公有领域 Tanaka Corpus。中文维基新闻以 `revision_id` 补全 `https://zh.wikinews.org/wiki/Special:PermanentLink/{revision_id}`，贡献者见原页历史。

- `en_bigram.attribution.tsv` · 1,940,321 条 · SHA-256 `39a6d0c2bddcde35ea21c2e605a735f38162d36d48613b2d8c13ef84f40a8753`
- `en_words.attribution.tsv` · 2,042,529 条 · SHA-256 `96faa3c4241f473fd51a7b71ad090db7309bd74f6c9b022ab0cc92ea80c5138d`
- `ja_bigram.attribution.tsv` · 236,568 条 · SHA-256 `0d4a28a3980a838064d625a6a56c1d2d5f7090501e83e0915400a97a18c0587e`
- `ja_word_freq.attribution.tsv` · 249,021 条 · SHA-256 `f8d6552f967fda1b7ba2d21230c1a264353523b6dc1e6a0a3ee90842ff1fd5cc`
- `zh_bigram.attribution.tsv` · 89,381 条 · SHA-256 `2ef496e5ef797e36906ccd58e679e0996ffc9d4e995f05fff35e804a7cd15150`
- `zh_bigram.next.wikinews-attribution.tsv` · 7,813 条 · SHA-256 `2fa24f6ef9c100e05be413372699de4e0bab10aff76d4c77631a05ae2b5a0f07`

Tatoeba 贡献者账号

````text
000sharris000
007tokyo
00shoujikisou
0789392767
0987654321ok
0ni
100nosewiggles
12882
12Daniel
12sea21
1753191944
19521chaos
19841984tk
2001
200rabbits
2013ik50
21violins
2938065914
2oid
3040403
400S
442436179
4567hmm_
4ier
58mph
59
5nova
5rree5
6askan
6b
6dDcHYgMAg
6jou
745404527
7egoist
7evenbananas
8011794255
8684
880326119
888goober888
8lovedog
902308
999yudai
9h0ost
9iam
__
___12
_anna
_LoLa_
_minwoo
_s1v3_
_undertoad
a15997853561
A2
a582252370
a5urbanipa1
a_coder
a_dernellis
aaaamnnnujjjj
aadrian
aaliyan
aandrusiak
aapang94
aapiane09
aarikpokras
AaronCaseyIs
aaroned
aaronibus62
aat2u
aatofighian
abadf
abburns
abbymae111
abcd
ABChessel
Abcormal
abdab
Abdaresrif
Abderrahmane
AbdMMansour
abdo123
abdu99
abdu_mka
Abdulaziz
Abdulwahab
Abeer
Abeotat1948
abeskies
abhu
abidaomak
AbiezerFm
abiniz
abkhaz
abled47
aboubasha
Abra
abracadebby
absvfx
AbuAminkurtoot
abumk
AbuOmar_Sabbagh
abutner
abyssalalice
AC
ac2027372210
acamacho
ACB
acbarbosa
acell
achorn
aclogar
acnevins
acorn
ActelOc
actualtp
acvector
ada_b
Ada_Virus
adalia
adalpari
adals
Adam78
Adam9812
AdamG
AdamKaan
AdamRotmil
adamtrousers
adaycito
Addison
Adeelpk
Adelpa
adept_379
adg
adiante19
Adil007
adina
adjlyhwwn
adjusting
adl
adlerq
Adlib
adlnbvrtn
adm
admiral
admor82
admvvv
AdoHaha
Adou_Fr
adri42
adrian_1067
adrianxu
Adrien_FR
adrien_mxm
adrifsa
adroguense
ADUTIE
Advanced
adwaith
adynee
ae5s
aebijjang
Aeetlrcreejl
Aekuqre
aelena
aen2610
aengelberg
aer4321
Aerbay
Aerhus
aeriph
aestate
afeinberg
AfricanQuant
afternoontea
afyodor
Ag12x
ag74
agapionok
agatusss
Agestur
Aggriken
Aghanim
Aghlimas83
agio
Agnies
Agny
agotaanna
agrakal
agrant
AGreatWaller
agro1986
agusb1
AH865
Aharlekyn
Ahha
Ahiru
Ahitos
ahlec
ahlisbon
ahmad_ahmadi
Ahmad_Safi
Ahmd
Ahmed_Waleed
AhmedJamal
ahmes
Ahmet
ahmetakcal
ahtapot
ai_solutions
AidanVidal
Aidys
Aihe
Aiji
aikidave
aikoniv
ain
ainqadir
ainurshakirov
airiek
airman
AirstripOne
Airvian
Airy
aisajan
aisdfnik
Aisha
aixvee
aizuddineismail
Aj
AJ_110
Ajay
ajaystxus
ajdavidl
ajgajg1134
Aji
ajje
ajlee2006
ajmck
ajohndee
ajonsson
AJS
aka
aka_aj
akaihen
akakunai
Akatsuki
AKDiscer
Akem_20
Akenaseryan
AkeruT
Akh2403
Akhi
Akhil
aki21ogita_gmailcom
akin
AKINCI81
Akita
Ako
Akradna
akrav
akselamazigh
Akseltinfat
AkuNeko
akvo
al
al_ex_an_der
Alaakhalid
alabama
AlachuaCountyBill
Alairis
AlanF_US
alanood
AlanRominger
alaptibor
Alba
AlbadeG
Albannach
Albert
AlbertaJ
alberto
albertodelf
AlbertoGS
albertwang
albrusgher
Album9505
albuseer
alcalino
alciono
Aldain
aldar
alec
Aleco
Alejandr0
alejandra__
alejogt94
Aleksandro40
Aleksandros
Aleksej
alekso
alemfarid
aleppo
alester237
Alex93
Alex_M
alex_witoslawski
alexander
Alexander_M
AlexanderNevzorov
AlexandreDupont
alexcasper
Alexini
alexisslay
AlexJ22
Alexlegende
AlexM
alexmarcelo
alexmaur
AlexParrish
Alexs
alextato
alexvinidiktov
aleyda
AlfredoSeimandi
Algentem
algernon
AlgideAmygdale
alhasani88
Alhumaidany_1990
Ali1234
alialshishani
aliast
aliata_adam
AliBeadle
alicam1010
alicanto
aliceinwire
alicetia
alicup
Alieen
aliene
Alifono
alik_farber
AlinaYakovleva
Alish
alishalikescats
alissa
alitaif76
Alizen
alkaitagi
alkhaldy
alkhteng
Alkrasnov
allasobirova
alleins18
allenmanbear
allmarangie
allopathie
allsamadhan
almer
Almi92
aln
aloannguyen
Alois
Alonf89
alpaycom
alper069
Alperimmmmmmm
Alpha
alpha1
alpha666
AlphabetQi
Alphae
alphafour
alphanumeric
alphastrata
alpucca
alreadytired
AlsayedMohamed
alsing
Alska
AlteredBeast
Alternia
althead
altusi
Altyn
Alucard
alvations
ALVChavacano
alvinsbored
alvren
always
ALyes
AlYisUn
alywin
Amamelia
Amanarora
AmarMecheri
Amastan
Amasugi
amazigh
Amazigh7
amazigh70
Amazigh_Bedar
amazighgirl
Amazighnarif
ambarbuz
amberray84
AmberShadow
Amberwei
ambsey
amcp
Ameer
Amelia04
AmeliaC
AmeliaLaurens
American
americanescu
Amessikel
ameya
Amgaray
Amghar
Amico500
AMIKEMA
amir_212500
amireghbal
amirkarger
Amittai
amk
amkisko
Amnafeq
Amntag
amoeba
amrbekhit
Amstan19
AmsuqqelAmaynut
Amuro
amuzak1119
amy109
amychang
AmyJean
amywan1982
Amzir
an_hien
anaadrus
anaga27
Analu_Kalaka
ANANASA
anankei
anassara
anattado
anbu
anciental
anders
andibing
Andic
andie621
Andoromeda
Andre007
Andreacozzolino
andreengels
andreesurya
andreigromit
andrej
andrenpereira
AndreoPeetermans
AndrePaulo
andresangelini
andresevargas
AndresR1994
Andrew_B
andrewfx51
andrewgtreantos
andrewmc
AndrewR231085
Andrey
Andrezs
andri_en_grey
andrmene
andro
Andy_Andy
AndyC
andyjm88
andymakespasta
aneesap
ANEESNT
anemone
aneris6
Anfasa
Angela
angemon
Angie_89
ANH_DAO
anhgosho
AniDeer
Anidejee
Anifanfula
Anilam
anilomed
animyrch
aninaaa02
anjan
anjin
anjurii
Ankio
ankipedia
ankit366
anko
anmaretto
Ann74
Anna00
Anna10
annab
annabelle
AnnaHX
anndiana
anne
Anne_Paen
annewate
AnneWy
AnnieLouisa
Annika
Annushka
Anon
anoosha
Anri
anrialach
Anskora
Anteemony
Anteroinen
Anthaus
anthearuiz
anthonyb
AnthonyFP
anthrax26
antmya
antonb
Antoniocjf
Antoniok01
antscavemen
antyriad
anubhav
anubhav93
anuraag
anushka
Anxxos
Anyone
anywa
anzart
AOCinJAPAN
aohta
aoi0913
Aomori
Aoshiroi
AoTsuki
ApAdAnA
APagano
Apex
apglopez
Aphima
ApioDelPueblo
Apkaloo
Apollogeist
APOLLON
Apulia03
apzzd
aq_aria
Aqn
AqQoyriq
AqQoyriq_1
AqrratWsamRaz
Aquatack
aquatius
arabela
arademaker
arahlen
araneo
Arania
ArasanRavi83
arashi_29
arashmehrad
arbaro
arbsemo
Archangelix
Archeone
archer_root
Archibald
AreusII
arezoo
argabo
argentum
arh
ari_diary
Aria
ariarin
arie
Ariel120292
Ariel131
arihato
arivkai
ArizonaJim
Arkylie
arlene
arliang
ArminAshrafi
arnab
arnarsmata
arnxy20
Arobaz
Arondayot
arono
ArOoj_143
Arraroak
Arriev93
Ars
Arsal
arseniiv
Arslan
arslun
Art4704
artbagel
artem343
artemlyubchenko
Artfanster
arthurf
arthurhh
artlader
artur
aRubes
aruhito
aruhuredo
Arura
Ary
AryKiss
Asadamcan
AsaeP
asakoasakoasako03
Asakurayoh11
Asari
asbronaut
asfevaw
ashalynd
ashmoran
ashulga
Asif
Asilin
asimoes
asiu521
AsizDeg
aslakg
AsliAbbasi
Asma
asmaa
asmaf
asnorkin
asosan
astriddegaste
AstronautKangaroo
astru
astyng
astynk
asula
asuliu
ASV
asveja
Asynja
asys
ataraxy
atc
Atervanda
ATES
ATG
ATH
athakaspen
Athomas
atitarev
atlilobya
atmarksharp
Atomo
atomsk
atp7_7_7
atreides_
atsukoloid
attachouallah
Attack_Infantry
Atversch
AucaCoyan
aucampia
auditlog
augine
Augustus
aungkyisoe41
aurelie
Auride
Aurix
austin226
austininchina
austinweiss13
AutoBot
autuno
auxitt
auzer
avac74
AvAdam05
avandivai
Avanna
avayert
avenelanna
avi1000
avidrucker
avirex
avoidingrealwork
avshelar26
AwabiJan
awad
awael58
awesome_kimbos_123
AwesomeSheep48
awiz
awkwardcultism
awynands
axcutul
axersmutual
Aya
Ayalche
ayc
aydincan77
aydink
aye1995
Ayemin
Ayer
aym
aymen
Ayoubbenaida
AyourAchtouk
aysshsh
ayymao
azad12
azadan
azarbad39
azcor
Azer
aziza
azizbekno9
AzizFarouqi
azjani
Aznay
AzPolyglot
azraelgnosis
azulhana
AzureFlowers
AzureX120
b1013226_K
b2404981
b3nf4t
B_C
Baakamono
BABAL
babayoshihiko
Babelball
babelpoint
Baberino
Babilfrenzo
babisT
badgerfan
baerle1208
baetota
bagonyi
bagustris
Bah_Dure
BahaMansoub
Baharowski
BahDuring
baiju
Bailedagaiola
bailujia
baisong
baixue
baiyongrui
bajama
baji999
bajolo
bakaveka9
Balamax
Balinto
balkanbalkan
balli34
Baloushi
bandeirante
Bandivagyok
Bangoro
banichka
bannedagain
Baohuynt
bapouy
baraban
barb
Barbi101
Barbiche0
Barend
BaroForos
Barra
barrima
barryo
bart
Bart_Demeyere
bartbartez
basaundi
Bashir
basilhan
Batko
BatmanD
batou187
batsheep
battalgazi
baudelaire
baumstumpf
Bauyrjan
bax_je
baxtree
bayram61
bazsieszti
BB__031216
bbchan44
bbegrizzly
bbranigin
bccomm
bcdavasconcelos
bdanner
BE
beachcomb
beannie
beano09
Bear
BEASY8
Beatminister
beatrixvasc
beaushiny
beauzavier
Becca
becky82
beckykubick
becs
Bedeutung
beeccy
begll
begood
behzad
bekindtoall
Belcantante
belgavox
Beliashas
belkacem77
Bellifer
bellyfuss1
belorusio
belvedere
belvis
Ben200
Ben26
benavery
benbika
benblue20
BenGheens
Benjameno
benjamin_netanyahu
benottoman
benthomas
benutzer
bephana
Bergthor
Berkay
BerlinJakarta
Bernie75
berrbahr
besarlalluvia
Beshir
betaner
betigre
BetoBob
Betsemes
BettoBr
beubank
beyzanurkngr01
bferrant
bfrsoccer
bfsutian
bgaskin
bgertzfield
Bharti
BHO
bhwitz
bi
Biafraland
Bianquita
biber
Bibiaaf5c
bichodebola
bicolino34
big
Biga
BigBandaid
bigdisc0very
bigfatpanda
bigfellow68
biglion
bigtorius
bigway
BijendraHansda
bijin
Bikkietin
BilalBouy
Bilberry
bilginhalil
biliken
bill
billt_estates
BillThayer
billy_boomo_2
binbinliang
Bing05
bingobing5000
bingxiong
binu
Biologist_Ahmed
bionicboy
Birago
biraykocak
birdfarm
birdie
biscotto
bitchoftheseus
Bitefasnowia
bites
Bitirim
BivouacCanteenBar
bixen65039
bjowi
bkong88
Bl00dAdAnA
Blabla
black333
BlackHoler
Blackien
blackslate
blaho
Blair0113
Blanka_Meduzo
Blargian
blay_paul
Blaz
blaznivy
Blejert
BlockeeR
blogscot
blu
blu747
BluaPapiliono
blueberrry
Blueblaze
BlueDecember
bluedragon123
BlueLagoon
bluemanshoe
bluepie88
blues
bluesapphjre
BlundaInte
Blurk
bluwy
bmarrow
bmaynard87
bmeecgkan
bmorsello
Bnu
boanw
BobbyLee
bobking12
Bobob
bobobo123
bobomaygo
bobson
bobstah
Bodi_Baski
bohande
boink
bojana
bojnin
bokuboku
Bokunatsu156
bolaurent
bolt6
bombenhagel
Bond21
Boneshj
bonney12
bonny37
bonvasilisa
boobear
boogiepop
books
bookshelf
bookwolf
BooMie
boosure
Bootlander
boracasli2
Borbie
BoriQa
borke10
borke100
Borkonall
Bosco
boscowitch
boshigorge
bosnabre
boston2390
Both6546
botshy
boukensha
bourdu
boxeur
boyhero
bpeel
bRa1nST0rM
brad
BrahimAzwawi
brainman1800
BrainStorming
Bran
brandini
brandur
BranTheOliver
brauchinet
brauliobezerra
Braunberg
BraveSentry
Bravus
BRCoolata
breadandroses89
bretsky
Brian255
BrianLegit
Brianna
brianskold
Bricxjo
brightblackhole
Brin
Britvian
broken_keyboard7000
brucenator
brumi2
Bruno_Lopes
brunobeltran
Brunosprak
BRW
Bryanr12
BRyeO12
brymck
BSanswrang
bsc2015
bserog
bsragrl
bsribeiro2
btball
btownauto
Buacity10
Bubblyworld
buddy6621
Buddy_Muldoon
Budz888
bufo
buidinhba5
bulhaa
bunbuku
burak
Burak_
burakaktas
Buri
busic
BUSRA16
buster_blu
busymanhenry
butkam
Butterbur_Umbrella
ButterflyOfFire
butterflywinds
Butterworth
BuzulkusuPenguin
bwpanda
Byna
c_shine
CA
cabbage
Cabo
cachorra17
Caecilius
Caesura
cafe
cafeclimate
cafoc64474
cafulur
cagdaseksi
cagey_cat
cai_lw
cailey06
cailleachnangadhair
Cainntear
caiocloud
cairnhead
caitoceallaigh
caiusmaximus
cajunesque
Cak_ypa2010
Cakhin
Caku
Caleb
calebante
callmath
calmanani
Calvo
calypsow
cam2968
cambodiatransportser
cameosis
cameron
CAMERONCASSIDY7
camilo1903
camilou
camilozeta
camouat
canadabound
CanadianBoson
canan
candistyx
caneel2023
canepa
canerj
Cangarejo
canistrophedon
CannedBread
CanonNi
canonrebel
CansuVarol
Caparzoo
Capellini
capiscuas
caponych
caprolix
captain_udon
Captaindc
captcrouton
captflint
Capuchin
CardinalRed
carenas
cariito
CarlB
carlosalberto
carlosboyero
carloseperola
carloszo
CarmBri
carols
carou
CarpeLanam
Carradee
cartals
casaniere
casperdewith
caspian
CaspieChi
caste1998
Castro5432
CataG
catakaoe
Catamenia321
cataphract
catapri
catarwww
catcher
Catedral
cathrynm
catimini
Catriona
Catz1987
cavichonti
cazort
cbail
cblanken
cburgmer
CC
cc_neko
ccotter
CD
cdani
cdcjr
cdragon1983
CE
cedo
celeriac
celesteaustral
cellath
Cemil
cenk
Cerenade
ceres629
Cervi
Cerwjenawka
ceviri_atolyesi
ceyenna
cezar57
Cezrun64
CF
cfreeman03
CH
chaarii_jpn
Chackoony
chadalpaugh
chaDQI
Chaiya
chajadan
chaliapin
Chan
chanchan
chandelier
changerduo520
changsubbs
chaos
CharChar
charles
charleskwc
charliechip95
charlieo
charlotte13
Charlotte875
charlotte95
charlottequelcvez
Charmander
CharmQuark
charprinny
chasingsheep
chatparle
chaule3
chawaywang
chdarwin
cheakira
cheazyname24
CheckPointOne
cheeeeesus
cheeheerow
cheeseisdisgusting
cheesr
chelita2
chellykins
Chelsea
chemgio_2001123
Cheng
chenglong
chenruby
Chenweijun
cheri
cherryband
Cherubian
cheryl_kannan
cherylting
cheskakim
Chevere33
chibiex
ChickenKiev
chiedegozaru
chihiro
chil14r
Chimera
china_njlsc
ChinesePoster
Chipiliro_Chandamale
chipphan
chiyochan
chloe77
chloehuangAtsugi
chluer
CHNO
Chocoloca
Choctaw_Irish
Choe_Gyeong_Geun
chordtoll
chowhak
Chrikaru
Chris
Chris1309
chris3spice
Chris87
chrisco_c2
chrismerck
chrisrice314
Chrissi
christian42
Christiane
ChristiKolin
Christophe
chriswnw
Chromatic
chtaktrk
CHThiem
chubbard
Chuck
ChurroC
Chus
chyiz
cia09cr
cia_UnitedStatesNa13
ciampix
Cibrani
cienias
Ciernet
Cif
cihanaxu
Cindrogriza
cindycute
cinqhiboux
Cintra
Cirilo
cirosantilli
Cithara
Citrine
civiricus
ciwlx
cjane
Cjdron
cjmanders
CJones
cjwfcs
CK
ckarakuzu
ckmr
cl
clairyfairycake
clakre
clare
CLARET
clariceachuu
claudiofreitas
claudirvz
Clavain
clayrat
Clediomar
Clepsydris
clfrye
Clic
cliff900
Cliff_Tatoeba
clio
Clive
clm333
Clockworkbred
cls
Clyzte
CM
cmdaniels
cmg
cmmike
cmsssssss
CN
cntrational
cockyhen
Cocodrilo
Cocorico
Coella
coerce1
coffe94
coffeeclimate
coffeecoffi
coffeeinacan
cogas
cojcoj
cojiluc
ColawithIce
Colbo
colie83
ColinG
collinssuarez
colonqn
colwem
Combine988
Con_123_gona_4567
concocnho
confusedchild02
confusion
Conjuice
connie0804
Connum
ConqueRRoR
conseque
contour
contributor
coobit
Cookie
Cookie_cat
Cookie_san
Cookiejardino
cookies4all
coolazice
CoolBreezes
coolcoolercoolest
coolo
cooper
copecopecope
Copella
corbinjurgens
coregame
corina
CoronerDaniel
corvard
coryleach
cosecose
cost
cost_
Costi
cotanza29
Cottonee0418
coudykid
CouleursCrim
coven
Covered
coynejeremy
coyo7e
CP
cps
crana
cranewang
Crataegus
Craxic
crbk92
CreativEcho
CreeperVLin
cremino
crescat
cribe
cringefactor
cris
cristina_fulginiti
cristinae
crnel727
crno_srce
cromwellt
croogie
cRoOnCh
croquettegucci
Crowbar
cruella
crunchyt
cruzedu
cruzedu73
cryptowallet
CS
csabus
CSDavid
csmjj
csstutorial
CT
ctkjg
CubeAlgs101
cubean
Cuc
cueyayotl
cumori
CurlyBloke
Currentlyabox
cursivedecay
curtd0g
curtisdavid
cutebunny
CuteGirlLeia
cutenababoy
cution
cwil
cxnhiieano
Cxom
cxpadonis
cy3
CyberneticianDave
cykel
cymanteg
cynthia
CynthiaGAN
cypherpartiv
Czar
D0UG
d_burfoot
da20
dabmaster420
Dabrowskiowski
daddysprowl
dadidas
daed56
DaedalusDancel
dafp
dag0310
Daga007
daggad95
dagnaq
dagonzalezce
daichan
daifons
DailyJapan
Daisaku_KUBO
dajkalaszlo
dalacin
dalanmiller
dalia26
dalp
Dalyup
Damari
damascene
damion2013
DamjaMS
damkay
dan
Dan13
dan1ruusianspanish
Dana
DanaDescalza
Danamzdame
Danberry
dancingblade
DancingHorses
dancor
dancurtis
DanDaMan020
dandan4doris
DandyDucky
danepo
dangell
dani0408
Dani6187
DaniE
daniel_heurlin
DanielDan
DanielDaniel
DanielDeik
danielestrigi
danieljtah
danielshi
DanielTzvi
danieru2462
Danika_Dakika
Danka
dannylow
Danquebec
dantat65
Dany74PL
danyalosius
DaoSeng
Daoud_OUAMARA
darckense
Darcycamp
Dardasavta
Darellur
darinmex
Dario
Dark
Darkbloom
darkgaze
DarkHollow
DarkLinkXXXX
darklulu
Darkmaster
DarnYeet
darooo
daroth2504
Darragh_jd
das_Ame
dasbeispielholz
dasfunked
dastermaf
DaSydsta33
DataFlower
DataFrame2026
datrukup
davearms
Daved
Davellan
daveoily
davepier
David
David145634
david16
davidb
davidbolivar
davidcwalls
DavidDias
DavidEspenlaub
Davidgo5867
DavidMansaray
davidmbusto
DavidNguyen
davidtrembla
davidvdb
DavidVm
daviid_98
davis094
davjd
dawee58
dawidmigacz
Dawn
dawnbreaksopen
DawnH
dax00
dayofrei
Dayvison
daywo
dbahasa
dbg131
dbouna
dcarthik
ddnktr
Deacher
DEADMAN
Deagger
DeanFumu
Deanna
deanoeba
deanrobertcook
dearyardsale
deathpulse42
deathwing
Debbie_Linder
DebbieT
debian2007
dec
Decoder
dedeAH
dedukakapanadze6
deejeypatel
deepak7121
DeepDarkSea12
deepsensation1
Deerhound
Deestor
DeezLangGods
DeguSan96
Dejo
Dekkel
Delayedecholalia
Delian
delstein
deltadave
demilune
demiurgastel
demoanokkelate
DemonicSatori
demremustafa
deng
DenielElfu
deniko
DeniseAzevedo
denizakdeniz
Denizar
Denizbulut
DenizErtekin
DennisGiusti
DenO
DentelaPexor
denzel
deparuma
deredere
Derek495
derevnjaaa
deric
dericteng
dermberg
Deroman
derpapottamus
Desanida
DeSha
desk
Desparil
Despear
Dess
dessi71194
Destiny
destroyants
DeStupfl
DetErMinNavn
devf16
devilyoudont
devmarx
dexique
dexireo
Dexterity121
deyan97
deysub
deyta
dfordivam
dfrankmv
DG10
dgibbons
dhananjay
DHD
dhirensahu
Dhoru
di7
diana95
diana_brain
Dianochka
dibdin
dickman
Did_Panas
diegohn
DiePain
DiffEquation
Digie
dijek
dilek
dilo1
diltat
dimap18
DimitarParushev
dimitris
Din
Dinadinu
dincogan
dipdowel
DiphenylOxalate
Dirk80
diroco
Discipulus
Disconnect
DiscoNostalgia
dispy
dividebyd
divijo
diviner
DJ_Saidez
Djd_9
Djef_Messaoudi
djinni74
DJT
djtait
djwalker
DjWLaan
dkl9
dknws
dkulp
dlobok
dma9
dmaddock
Dmessaoudi
Dmitrij15
dngzz1
dnjst
dnswrsrx
dnzakby
dobleahl
dobled
Dobroskok
dochash
doehae
doemaar14
doezeedoats
dofry
dogcoll
dogukand
Dogukhan48
doinitallnow
dokkol
Dokuyaku
dolan
domi
Domingo33
dominik100
Dominika7
dominiko
dominix4444
Domirano
domiriel
Domitori
Don
don_ramon
DonC
doneja
dongwang
donkirkby
donlogs
DonTae
Doolotbek
Dora
dora98
doragon
Doremi391
Dorenda
Dorlota
Dorothea
DostKaplan
doswans
dotheduyet1999
Dottyeyes
DoubleBeast
dougr99
dougwalkerfan2002wow
doviende
DoYourDailyDuo
dozens
DozoDomo
Dozyjones
dpakshimpo
dpcossio
dq
dr
dracae
DracoKall
draeklae
DragonM
DragonPloyglot
drahcir
Drake
drakeling
drbugbait
dreamer
Dreamk33
dreiundzwanzig
Dreneejr
dresisto
dressguard
driada
DriedGrapes31
Drimann
Driv3nfromwithin
drjuly
drkdrk15
drnm2
drowsykush
Drozak
drsrini
drvanneo
Drwhooooo
DrWinters
dryhay
dtedac
dtinny13
DuanCongCong
Duck
duckbest
duckington
Ducky
duke
duma
Dunameitor1
Dunbab
Dunpy
Duophased
DuosDragonPolyglot
durka42
Dusaniela
dust_bunny
Dusun_Les
dusya
Duvanov
Duwareon
Duyu09
dvalmont
dvdemirel
dykova
DylanTonic
dynamo
dyuuuuuuuuls
dzllztm
dzoja
dzouras
Dzsonny
DzWnG
e4zh1nmcz
e78xx_xxx
e_pileckis
eadbannon
Eadlyn0823
eagjkrehjkgherjkh
eahxxx
Ealdwimor
eamost
Eana
EarlD3
Earsears43
Earthlark
earthsophagus
easononizuka
eastasiastudent
ebel
ebf84cb0
ebi1966
Ebichan
ebob52
ebonheart
ebrahim78652
ebricca
ebrubilir
ebubekir
Eccles17
ECHOOooo
Eckhardtgabriel
ecl1
eclair
Eclipse5632
ecorralest101
Ecwiese
Ed
edbc
eddiegab
eddielyn
Eddygp
edelyn90
ederlezi
Ederra
edge3100
edi
ediosn0424
Edmund
ednorog
EDOBEAR
edoreld
Edouard
EduardaNasc
EduardoST
EduardoTirado
EdwinPujols
Edy_Wolf
ee3beans
Ee_un
Eesa
Eevee
eeveeta
eeyinn
efaresdi
Efe
efederer
efinah
Efsun
Egao
egg0073
eggershead
egvalencia
ehrencrona
ehsansia
EHsasi
eidoloy
einasmuhamad
eiocha
eirik174
Eisenrot
eishiya
ejvalle
ekenyon
ekgermana
Ekselans
ekvintroj
El_mas_capo
el_otro_Stephen
el_vecino
eladi96
elaichi
Elaineeeeee
Elbow
ElClonguero
Eldad
eldhose
Eleanor
elefseria
elena_chang
elenachang
elencw
elenderg
Elenia
elephant
eleutherothentes1
elfsrydn
elgranjuego
Elheym
eli62
eliaz791
Elie
elifak
elijahbarrett
Elin
elisei
EliTheCoder
elithyia
elizabethchan
eljaque
ella695
ellasevia
Elliot2560
Elliv
ellsworth
elmassoudi
elmetal
elread
Elsanto
elsherif
Elsofie
elsteris
eltacodemex
eltohaga
Elyte
ema_rega
emanresu
EmeraldDoge
Emersono
emida
emigonza
emika
emilyclare
EmilyDeWahl
emine06
eminsv
eminyilmazki
emirhandmr
emitxab111
Emiwoo
emma_zunz
emmanen
emmaR
emmarghx
emmettricks
Emmy
emopaul
emory989
Emperor
EmperorCharlesII
emprisdurden
emptybook
emrekargi
enara45
EnbyARO
enchanted
encikkucing
enclectm
end
ender
Endrio
endycj
enebi
engberg
englishchinese
EnglishFreak
EnglishLover
engone
Enigma_Window
enisozcelik
Enncke
Ennocb
enoc_vt
Enrike80
ensana
enteka
entusiasta
enwilson
Enzo
enzubii
eo_as
EoghanM
eperparfe
ephirein
EPiph
epiphany
Equilingual
Eratheone
ErdemTan
erdeniz
erebea
Eremon
erfre_eu
Ergulis
eric_vandenburg
EricPiphany
EricYarnell
erik21889
erikinkinen
erikspen
erinspice
eritain
erixa82
erixa83
erkanceylan
ernesto
ErnestoIslas
Ernie
errant1
erraticfaerie
ertukrm96
Erwan29200
ErykWdowiak
eS
Es2Kay
esakristina
esbe
escudo119
eses
eskcourt
eslanguage
Esmatullah
espamatics
espatonay
esperanto
EsperantoFarsi_Robot
Esperantostern
esperanturk
Espereto
esperio
Esphiritu
Espi
espjulie
EsraaTawfik
essentialincognito
essi
esso
estambulista
EstasKorea
Estebitan
Esto
ET
etala
etecachegois
eternica
Ethan_lin
etoile
etok
Etost
Eugell
EugeneGS
europeanlanguages
eurt
Eva420
evabarczak
EvaFranska
evan10593
evanbrynj
Evano
evanrichter
evatr
Eve519
evelynpt
evergreeniran
everlasting
Evermint_Fox
Everybody
everylanguage
Evie
EvilGenius88
evka
evkon
evwool
ewanf
ExampleDoer
excaelestis
EXEC
exeunt404
exjimmy
exodream
ExplorationEng
ExponentialYoghurt
eychang
eylemin
Ezatullah
Ezel
ezgita
ezura50
Fabe86
fabiobasso
fabioedri
fabricio5
factor828
fadhil_riyanto
fadi
faehrmann
FAErika
Fafa_1
fafs
Fai
Fainda
Fairlight
faizal
Faizyrooma44
Fajrereto
fajro
FakharShafi
falcons84
falekseev
faleman
Fanki
fanty
Fara
faraway9911
FaridTrad
farinello
Farkas
farmersa
farnaz
FarnworthPatrick
Faruq
Farvoyager
farzandeljavan
fatci
Fateme
fathe
fatih
FatihUst
fatma27
FatPig
faw
Faxix12345
fayelah
FB
Fbaiai
fbayer
FC_Barcelona
fcbond
fdelbrayelle
fdhsdfjfgf
FeAst
Feba
fedmartinez23
feichaishu
feifei
feiningyuan
fekundulo
felicia
felidad
Felipe
FelipeG
felix63
felvideki
FEN1X64
fendtwick
fenfang557
fengli
fengrim
Fenrir
ferbigode
fercheung
FerenczPatricia
Feri5
ferka
FernandoMTz
ferra
Feryll
feudalism
FeuDRenais
FeuDRenais2
feyero
feyMorgaina
Feyza
ffuentes
fgedikli
fgreco
FI
Fiarill
ficion
fieryjack
figgles
fihyer
filipe1238
filipe_s
Fin
Fingerhut
Finn7200
Fireblade75
firefoxuser
fireproofblaze
Firesoul7
firespeaker
FiRez
fischer543
Fish
fishda
FishlandicFishy
Fitiko
fivehills
fj_nambala
fjay69
fjrjdk
fkazmi90
fkfikret
FlamingBee
FlamingTofu
flaregun
Flargus
Flarona
flatwound
flaviaelizabeth
flavio78
flaviodesousa
Fleavens5
fleur74
fleurbheara
fliegster
FlinkPoyd
flipback
flipe
Flippo
flitz
Flo77
flomper
flopast
florence_arctica
Florian
flow
fluffyrenamon
fluffyUser
FluxDGTL01
flysun
fnagai
fncischen
fniessink
foamy
fobos3
focmen
Focusakker
fogh1
follyfudgel
Foogod
formiko
forsyth_rich
fouafouadougou
Fouroulou
foxu
fpp
Fr_G
franca
francaisr0wlet
francescaeckelkamp93
Francis
francisco
Francisco_M
franck
FrankeeD
frankou
frankowro
FrankP
frasersanders
Frazfaranto
frazigisto
frecklejuice7
freddy1
Freddy_hutauruk
fredwhyte
fredzed
freeair
freecudi
freedman
freequiet
freiberg_vlad
freibiermann
frempongemma
frenchcat
frenchlearner97
FrenZie
fresky
FretfulGiant
frog1011
FROG123
Froggieboy
frpzzd
frsrjake
frt
frzzl
FSLian
fsmskr
fsynirvana
ftmhty
fucongcong
fudede
Fueyes
Fugu
fukudamasanori
Fukuko
fullyfledged_pigeon
funghsu
fup6m3vj0
furagwa
furatdo7
furoraceltica
furrykef
futurk
futurulus
fuyushika
FWK
FXB
G3_79
g_j
g_man8744
Gabe_the_cat
gabesilk
gabjam
gabriel85
Gabriela122
GabrielPires
gabtags
Gabuliellu
GadafMemedi
gadeon
Gaeiie
gahllib
gaialoro
gaidheal
Gal
galiana
Galko
gall
galoosh33
GamalNemeri
Gamero
gamma
gapowell
garborg
Gardenia
Garrett_denni5
garthberry
garydale
GaryGaryGary
GaryM
garynw
garyuichimongiri
gasche
gasser
gatdet
gaudrep
gauravjiii
Gavbigav
Gawell
gay_boy
Gaz83
Gazerolaf
GB3
gcaplan
gdaniel
gdfusion
gecko1979
geebee60
geekly
Geeky_Green
geert56
GeeZ
gejamiko
Gekkidan
GemMonkey
GenbuNoMiko17
Genemdaffern
genericdave
genericuser
Geneza
Genie
genry13
genuineblood
geobijes
GeorgeHolt
Gepardo
Germic
Geronimo560
gerson
GewoonLeonYT
Gezeit
ggia
GHBookfreak
gheescoo
gheyret
ghobIn
ghostbane
ghostinfra
ghoti
ghoza
GHPL
GiaCatNguyen
gianich73
Gianpon
Gib
gibbles
GiggyMantis
giiraffen
gillisthom
gillux
gin
gina
GinaAxella
ginger
GioBo
giodivino
giru
Giselle128F
Giulio
giullina
gizem
GJR
gkchen
GLaDOS
glassiko
Glat64
glavkos
gleki
glenarcher
gleOsp
gleydin
gli315400
Globetrotter
GLOBULE38
gloeb
Gloria7
GlossaMatik
glossboss
Glossika
glottalstopperno2
gltapps
gluis
Glutexo
gmoura96
gmyoh64dx
GN
gnailuy
gnofs
gnomebubble
go_oo
Goatstein
Gobomaru
godarderik
GoddessSK
Goelano
GoFreeOgden
gofronty
gogoshanny
GoiKira
gokayburuc
gokhancin
goksun
gokustan
Gold
Goldendoor
goldenthree
Goldoon
Goldsun
gomaring
gomihog
gone2bacolod
gonnastop
gonsalet
Good222
goodlearner
Goofy
google
GOP
Goracykabanos
gordafarin
gordeldier
Gorialis
gorkaazk
Gorzash
Goso321
gouchi
gouveaj
GPHemsley
gracefully
gracehero
graczens
grahambond
grantortino
gravnash
graycake
Grayster
greedybaboon
Green03
GreenFrost5655
GreenPastures
greentuffet
greg9381
Grendayzer
greuze
Greyjoy
Greysea
GreySquirrel
greytheearthling
Grigore10
Grim_fandango
grindeldore
grinleysspa
gritbergoint
GrizaLeono
Grobian
gromenawer
GrowlCookie
grsmotorgroup
Grst4Ntmlgystz485791
Gruzilkin
guavalava
guesser
guichi
GuidoW
GuiFFI
guijiu
Guilherme
Guilmaeire
guimihanui
guivn
gul123asal456
Gulliver
Gulo_Luscus
gumblex
Gumiho
Gummi84
GundisalvusVitalis
Guney
guppypup
Guria
guroqui
Guroria
guryushika
GuSec
guskant
GussyBoy
GustaBR
Gustav249
GustavHRV90
gustonrankin
Gutembsf
guts
gutsylion
Guust
guyviet
guyze
gwend
Gwyddno
Gwyn
Gxejko
Gxojo
gxv2
gyokota
gyokusen
gypsy_sunday
gzappaa
h_aibe
H_Liliom
h_marti
habazbooz69
Hachiko
hackerman
hadawayman
Hadjou
Haehnchenpaella
HaffA
HAGNi
haimlevy
hajenso
Hakaku
hakan
hakim1bal
hakimdif
hakimsopiak
hakkeb
Hakkoum
Hakkuryuu
HaleBopp
halfagallon
halfb1t
halfdan
halibut
halime
hallelujahaluya
halucnation
Haluk
Halyna
hambird
Hamid_Kessal
Hamidb
Hamideh7
hamsolo474
han
han637376
Han_n
hanadokei
hanaYT
hanchingame
handsomelyian
Haneen
Hanga
hani
hanibibiru
hanksudo
hannah
Hannah_nguyenminh
Hans07
Hans_Adler
hansolo
hantol01
haohao
haomakk
HappyMidnight
happyui89
harans
Harinezumi
harishpuvvula
haritosh
Harpagornes
harry8985
Harry_Styles
harshnisar
Hartvi
Haruhi_Gafitas
haruka
HARUMI
hasan123
hasanyildiz
hasenj
hasentier
hashimi
Hashimoto
hashtag_blessed
hasnadinar
Hasnep
Hassan66
hasteslide
Hatfanz
Hatsurami
Hatta
haukie
Hautis
haveamission
haxu5
haya
Hayabusa
hayabusa_future
HAYACH
hayastan
Haydeeakin
hayrettin
haziqmir
hcbowman
hcougar
Heartemiss
heber
HeBerbom
hebrajska
heccele
hecko
hecko2
Hector005
hectorM
hectorvk
Hedede
HedefTuran
hedia
hefeiming
heffeque
Heinz
Heisenberg
Hekima
Helen_allegory
Helene
Helginka
Helio
HelioA
HeliumNeon_
Hellerick
hello
hello_frustration
Hellomarc
helloroto
hellosunshine
helmfer
helpa
helpema_krokodilado
helq
hemadripatel
hendjo
Henmesq
Henrii
Henrique5
Henrix
henrywijaya001
Henu
heo598
Heppeng
heppoko1987
Heracleum
heranje
herbalhillside
herchx
hermerinya
Hermesianax
Herobane
herrsilen
Hertz
hesaplarinkrali
HEY
heyanapau
HeyItsMark
hgrvz
hhyyhh4547
hi_andrew_quinn
Hic_Space
hichamnait
hickeety
Hidari_v
hide1105
Hideki143
HidekiX
hidemat
Hideousss
Hieplt74
hiepvn
hietjmo
hieuvanloc2004
hige
higehiru
highbeats
HighlandTroll
Hikari
Hikaru
hikoich
hilti955
Hime
hinahina
hinotorihime
hinto4
Hirame
Hirashiki
hiroki1988
HirotoH
hiroy
histumness
hito
hitori37
hitsumu
Hiwasherwany
hjcccompany
hjoest
hkfreddy
HL
hoanghiep
hoangngocson
hoangphuong_92
hochanlam
HocineBenamer
Hoctr
hoffmania
Hohen
hoishing
HOK
holdraszallas
holger_reinherzen
holland1905
hollisko
hollyl
holmesworcester
holomanga
HolyGhostClaw
homsar
honestlang
honeychip
honeygod
honeysuckle
hongsly
hoodahooda
Hoody_K
HoptoDot
horsebones
HorseOfCourse
hortusdei
hosa
Hosam
hoshi3914
hotakka7237
Hotaru
HotaruIka
hotel66
Hothenguyen1969
HOTL628912
hotmail1
HoubkneghteS
hounoki
HououinKyouma
House_of_L
Houshang
howd
howie
Howzah
hoyakoh
hrin
hsilver
Hsne
hsoori
HSUAN
hsuan07
huangfen
huanle0610
huizi99
hujiujs
huluc2007
human600
humding3r
humed_adam
humihiro
humilulo
humorous9830
hundo
Huntiger
hunzerf
huo3xing1ren2
huooc
husamalalloush
Huskion
Hussein64
hustledynamo
hutian
huynhphihung
hyakkaiseisi
Hybrid
Hyeseong
hyonsoku
Hypat
hzy980512
i3nihontv
iainmb93
IAlexI
iamgrim
iampo0kie
Ianagisacos
iankun
ianparri
iantez
iart61
ibkose
Ibrahim88855
IbrahimRary
Ibtarabishy
icantfindaname
iccanobif
Ice_cream
IceGirl
iceqween000
icfindik
ichawiyen
ichivivi20
ICThomas
Icydelle
Iden
IdiomHunter
idkidkidk2357
idle_hatemonger
Idont
Idopauline
ieflicca
IERT
ifethereal
IForTheSite
igarashi27
iggy
Igider
Igider15
iglauko
Igliwie
ignacio
ignacy130
ignis
Ignoto
igoryen
igxr
igyou_hime
iharmonize2
ihdh
Ihsan
ii_desu
iifle
iiujik
IJamLegend
ijikure
ikarus
Ikram67
Ilan2001
ilayde
ilhanmertalan
Ilia2
iliekchez
ilinasa
ilingualbay
ilkeraltinok
ilkeraltinok365
Illigmar
illiterate
IllumiZ
illustrium
ilovegreece
Ilssear
iltrex
iMaple
imboreeed
Imenebaiod
IMer
imjcooper
ImMike
iMochte
Imp
impclaw
imperiex
imytiti
ina
Inal
Inari
InaRoberts
inastar
INatsumeI
Incursio
indef
IndigoLily
IndoBharat
indoraq
indraozora
Inego
Ineptus
inestpereira
inez
InfinitusPrimus
infomaster
ingenius000
ingilizcedelisi
ingonito
inhisoka
injenior
inkarl
inkedpolyglot
inkplay
Inkpot
Inoue
insularis
int32_t
interactomica
Interpreter
intertime
IntiKissed
intratech
Inu
Inventorfrog
invokemoving
Ioan_Cristian
Ioana_Dobre
iocanus
Iolanda
ion_Carlos
ipsofacto77
irakos5
iriberri
Iriep
Irina_Ilievska
iris
irish
IronBeagle
irrationale
isaacandrade
IsabelleRain
Isach
isch
Ishao
ishbir
ishigoya
isitkismet
iskra
islandisto
islandisto1
ismael_avila
ismailzali
ismaximum
ISNad
Isomorph
ispeakyourlang
ispinoz
isrtcify
issadouba
issiao1024
isteu
IstTiat
iT4LL
ITA
italianlearner01
ItalNewbie
itsthejazzkid
iu
Ivan24
Ivanka
Ivanovb
Ivanovich
ivanpellegrin
ivans
ivarro
IVB
IvritLover
ivy
Iwashi
Iwiziw
Ixlosiddin
Iye_Tete
izimekko
j0rd4nkzf
j4p4n
J7vida
j_hpan
J_J_max
J_S
ja
jaber
jabirkhankhan
Jabling
Jabol
jacintoo
jackchak
jackcook
jackhayes
jackloring
JackRoberts
JackSchpeck
JackyJiaqiSun
jacobhu
jacoblaguerre
jacopofar
jacquiceung
jahana
jairovx
jake32008
Jakeira12
Jakeira34
jakob
jakov
jalcalde
jalex813
JameezTranslates
james2c19v
JamesB84
jamesbcn
jamesforsyth
JamesIII
jameslin011
jamesquek
jamessilver
Jamez_Bender
jan2023fim
jan_Aleku
jan_Kawika
jan_Ketalija
jan_Keto
jan_Lupelo
jan_Ne
jan_nule
jan_OkulaJu
jan_Santewa
Jan_Schreiber
jan_Seni
jan_usawi_sewi_o
Jana7082
janAetherStar
Janalisa
jandrade
Jane_Austen
JanErikJ
JaneTuski
Janevy
janLawa
janmato
janms
janni
JanoInstruisto
janOpa
jantoki
janTuki
japaliano
Japanfan
japegon
JaqueSo
jarbv
jared1981
jaredc13
JarHead54321
Jarno
Jaroslav_Dubo123
jasmaa
JASmin1234
jasonlo
jast
jasumasa
Jat01
jathonjet
jatubio
jaurk
javarara
javo
jawshx
jaxhere
jaydenms
jayefes65
jayjaying
JayNo
jayrod84
JayRS
jaystarkey
jaz1313
Jaziii
JB
jbdu
JBean
jberkel
jbermudes
JBG
jbiesnecker
jblinguaphile
jbor0081
jbsperanto
JBTBFDIG
jbuzz74
jcgillet
JCoram
jd
jdelgad8
jdmcowan
jdonnarumma
JDR
jDub
jea310
jean49
Jean_Claudee
JeanLuc80
JeanM
jeanne
jeanne1102
Jeannie
jeannie12
Jeannierocket
jeedrek
Jefepeters
Jeff
jeffr
jegaevi
jehaislescookies
jehosha
jej13b
jejda
jellorage
jen
jenardcabilao
jeng02
jeniusrox
Jenn
jennieforthesox
jenniferclaerr
jennifergrey
jenny123
jenny5752
Jens_Odo
jenwang26
Jenzibah
jeo
Jepang
jeremy
JeremyH
jeremyisggg
JeroenHoek
jerom
jerome
Jerry
jerrysmith
jeshaian
Jesse
jessica
jessie0422
jestor
jesuisunmonstre
jetkk
jettie
Jevgenija
Jewel
Jeydon
jezkc
jezykiija
JFMorais
jgauthier
JGGG
JGWS
Jhack
jhomel
Jhowwick
JHR
jiangche
jiangliang
jiaweikai
jienisi
jihaire
jillald_evans
Jillyappleseed
JimBreen
jimcor
Jime11
JiMin
JimiYoru
jimkillock
Jimmy
jimmy9pints
Jimmy_Lang1
jimmyrhcp
JimmyUK
jimnoss
jin1
Jin_Dehong
jingwumen
JinnyLinny
jinpt
jinxsimpson
Jio15
jiraixu
jirkak
jismith1989
jiterraza
jivago
jiwajiwa
jj1bdx
jjbraam
jjoeriman
jjtats
JK_Summerlin
jkao
jkk
jkosmin
jkyochen
jlamb314
Jlemien
JLGQ_
jlpinheiro1971
Jlscottuk
jm
jmadsen
jmcd93
jmdesp
jmdm78
jmelex
jmfcomo
jmhk
JMLlovet
jmolina116
jmricker
jms
jn8522
jnho228
JNQ
JnRouvignac
jnyca
Joachim10
joalo
joamator
joan_LanguageProcess
Joana
joannak
joao7889
joba
jobinjohny
JOE
JoeCool
joecool95660
joejames
joelparizi
joes
JoeStrout
joethesupercow
joey
joeycrunch
Joffrey
Johannes_S
johannessleon
johannjunge
johanrhg
johnasm
johnd
johnhy
johnisprobablybored
JohnKnaphus
johnny04
johnny15
Johnpham
JohnRail
johnreindeer
jojii
jojo
jojo73
Jojololly
joko11
Jokubas
jolfrito
jollywatt
jonasferraz
Jondel
Jonet
jonhicks2011
Jonirakess
jonizaak
jonlam
JonLDS
jono1001
jonojet
Jonpe2
jonr
jons_ling3
jonulawra
joo01
Jop
jordanlucas
jorge855
jorgearestrepo
Jormomo
joro
jorro
jose76c
Jose_Gomez
Josefwintzent
josematrix
Joseph
josephdlorimer
Josephlingo
josevalsa
Josh
josh612
joshitobuba
joshodude_1308
Joshua5526
Joshua_42
joshuaozua
josivangoncalves
jota58
Joules
joulin
Joutsentaika
jovecidasilva
joyfie
JPDavidson
jpense
jpond
jprichardsjc
jprudent
jpshepherd
jpsncl
jrdnbrowne1
JS24
JSakuragi
jsannemo
jshholland
Jshit
jsk
jSXesHRqcPB
jt2003
jt8900
jth
jthomasnull
jtr
juamoran
juanitux
Juankarlos
juankbiker1
juanp2000
Juba
Jubaamrani
Jubilee11
jubjubbird01
judahjog
judaismo
JudgeDeadd
judify
Judith42
JudithKiwi18
JueLuo
Juergen
jufyuhar
jugglercat
Jugunu
jugurta_namous
Jujugrubs
JuliaBeck
JuliaJulia
JulianCalde9419
JuliaRamos
JulieMDM
Julien_PDC
julitaite
julkhami
Jum
JumJum
jummy
junaidqadir
jungnet
jungsd77
JunjouLover
junjun1990
juno
juritch
Just_Balls
Just_Some_Guy
Justabrazilian
JustCallMeH
justhalf
justinbieber
justing1057
justingaylor
justpeachy
JustRandomUsr
jvlopes91
jwimmer
jxan
jxff
K1RB1L1TY
k8brady
K_hina
Kaa938637
kaaay
KabukiGurl
kadena
kadirsaglam
Kaede
kaenif
kaesekaiser
kage
KAGEMUSHA
Kaguya
kahkeshan404
kahmadi
Kai2313
kaiperkins271
kaistanb
kaithespanishstrateg
kaitlin
kaitlinroten
kaiu
Kaizo
kaktuswasser
Kalamunda
Kalashin
kalle
Kallie
kalm
kalmez
kalogrenant
kalyanshrestha
kamaxwel
kame
Kamelio
kamikor
kamikun
kamile
kamilfatsa
Kamilla
Kaminari
KamishiroRin
kamojun
kamuinosekai
kanadsky
kanameyu
kanaorange
kanbutsu
kanewest
kangkong
kanlaon
Kanmuri
kanochan
kansaijesse
kaoet
kapson
kapunga
Kar1na
karabat
KaraDrolma
KarbonKrystal
Kardona
KardonaBoske
Karei
karel36
KarenBrilhante
karenkee
kareybh
Karingui
Karl69Marx
Karla2600
Karlberg
karloelkebekio
Karok
karstenenh
karthik
karv
Kary
Kaseijin
KasperNymand
Kat
Katabasis
katalex
Katastrauff
kate15
kateh
katekat25
Kath
Kathereenah
Katheriinne
katherine425
Katie_Yves
katix824
Katjo_Mencanto
KatKoba
katleen
katshi94
katsmal
Katsuo
Katubeltza
katzensprung
kavita
kawaii
kaxxina
kayano
kayra220
Kayray
kayre
Kaze_Senshi
kazeharuhime
kazenochikara
Kazuki278
Kazune
kazuya00
kbharat1307
kblakes
kbrady
kbunkers
kby
kbylr
kcat37
kcaze
kchen52
keaupuni
kebsilli
kebukebu
Keder
kedge
Kedron_Brook
kedymera
keegi
keehaag
KeEichi
kefesh09305d1L
keir
keira_n
keistas
keita
Keith
kekette
Kekswaffel
kelemta
kelevgadol
kellenparker
kemalkaraca
kemushi69
ken123ben123
Kenbi93
kenji_yamada50
kenken
Kenneth
kensan
kenshin
kerbear407
Kerbear832
keremcik
KerenDeng
Kerstin
kesidi20
ketumarudashi
Ketutar
Kev_in
kevinhsu
kevinsito
KevinWang
kevlar67
kevmark
kevoow
Kevre
keybow
KeylinM
KF
kflavin
khaldoon
Khaled99x
khaledp16
khalidahmadzai
khalooz
khe
kheldarz
Khelm
Khengi
Khirthash
khornetto
khorsabad
Khortain
khungla
khurios2000
Khvalovsky
ki
Kiandro1596
kicky
kidaehong
Kiepier
kieranjpball
kijeEnki
Kikaigo
kikan321
Kikra77
kilahhxx
Killari
killaz
killer4o
killeralgae
killerpollox7
kilo
kilwann
Kimeiga
kimhkng
kimi
KimiP
kimse999
kimsora
kimtaro
kimvtaedomo
kinderpoke
kindpanda
kindred
King2E4
king999
king_dozz
kingalekz
KingBread
kingi
kino
kinoko
kintopp
Kiraness
Kirilo
Kirisu
Kirschen112
kiryopi
KISEKI
kiseva3
kiseva33
kishmary
KishoreKashyap
Kisu
kitab
KitanoGirl
kitkat129
kitler
kitnasannazsuzs
Kitoro
Kitsuneko
kittles
Kiui
Kiwi
KiwiCreme
kiyawang23
Kizono2
kjh
kjono
kjoseph
KJSOSO
KK_kaku_
kkflf4
kkupus
KlaasZ4usV
kleberlucas
klebermann
Kleinweich
kleklekle
Klemensas
klismangok
klvik
klzlueylx
kmt
Knabacxo
knifegod
knk4597
knnida
knz04
koachi
koak
koala
koba
kobaltium
Kochira
kodimav
koenfoo
kohanyirobert
koineko
koinu
Kojimano
kokage
Kokoo
kolin2009
Kolpan
kolver_emre06
Konall
konekoneko
konekozuki
konhuruk
Koninda
konkorde
konrad509
konradutkowski
KonstantinLukas
Konstantinosssssss
kontomilosza
koodelka
kooler
Koolhaas
koosy
kopplex
KoreanBeaver
Korekorin
Kori
korobo4ka
korosh_samier
kosame
koshak96
kostas
Kostia
Kotaman
kotik
kotobaboke
kotobuki
kotoklizm
kotonoha
kotowaza
koyakun
koyoi
kppenvel
KPX
krash
kremel
kremlin
krening
krevedko
krierr
kris514
krisaore
krishananth
krisher
krispy
KrisR
Kristinka
Kriszti
krisztianp
krobbyzw
krodo
kroeckx
krofna
kroko
krolpand
krrk
krski
kruko
krungthep
kruppek
krxze
krzysiek
Krzysztof92
ksjdragon
ksolina
ksuyghur
KTCXMX
kuanysh
kuarash
kubaw32
Kuddy
KUI
Kujira
Kuka19
kukla
kule
kulupuJeti
kuma
kumakyoo
kumiko64
kungfuhamster
Kunstliebhaber
kuntzsch
kunwoo
kupo033
Kuraimegami
KURAKU
kurarenka
kuriko_delpanda
kurisu
kurisuteian
kurisutofu
kurkoski
KuroiKarasu
kurono966
kuroyukihime
kurteago
kurthc
kurtiago
kuwasiku
kuyabiye
Kuyo
Kvantumo
kvietka
kvthomasboban
kwes2
kwhero
KXCAMB_
Kxeo
kyle7667
kyleadrian10
kylecito
kylelyk
kylewii
kyobotte
Kyogoku
la_cismas
la_kanro
LaArakido
labatteg
lablanu
lacerda44
Lachy
Ladin
Ladyinred
ladypinguin95
laetitiamg
Lagritta
Lahna
laichu
Laineychan
Lais_La_Aksolotlulo
Lajos_H
Lake
Lakeseayesno
lakunma
lalala
Lalourquieta
Lameen
lamejortraductora
Lancho
landano
landinggao
LangNutt99
LanguageBreaker
LanguageExpert
languagelearner
languagelover84
languagesandcoffee
Languageswithlorena
langue
langulo
Laoan
laofmoonster
laofu
LaPingvino
Laquin
LaraCroft
lareith
Larin
LarissaDeck
Larkspurlazarus
larryli
larrythomas
lars
Lars224
larsonnoah
larsyencken
las
lasolaco
lassakeur
laszchamachla
latet
Lathean
latifa
LatinSmallLettrAlpha
lato365
Laudemilson
laura_dono
laurafults
lauren
lavenir
Laverdure
lavinxi
lawka
lawyer
Layla
layu
lazarus1907
Lazer
Lazi_Ilir_Danga
Lazlord
Lazovic
lazycat
lazymoose
lazza
LB
lde
ldegraaf
LdjuherTaqvaylit
ldmichel
Ldyhippo
Le_puera_in_le_umbra
Le_Samourai
leafjensen
leandroingles
learngreek
Lebad
Lebensfreude
leccine
lee_wan
leean
Leedihuzur
LeeisureTime
Leeloobastet
LeeSooHa
Leetsan
Left
lefterav
legalghost
Legeartis
Legion
Leglaine
legume
leifika
leishenki
leka159
Lemmih
lemonhat
Len
Lenjo
lenon_perez
leo_eich65
LeoBeltran
Leolaaziano
leonardo
leonardv
Leonid
Leono
Leonroz
LeonuPedronco
Leopard
leoruilova
leoyzy
lepetitrouge
Lepotdeterre
Leppur
lerche
lesbianpetplay
lesgles
less_tat
leticiasato
Leto801
letsgolanguages
Letterperfect
letuananh
leucammieuvu
lev4uk_pavel2
levanah
levert118
Levi_Luowei
LeviHighway
Levington24
Leviszta
LeviYoder
lexiecalised
Leyata
leyla
Leynaf
lgrande
lguy4
li0n_grAbbd_ankle
lia
liaison
liangh
liashi
LiborSupcik
Lich
lieknins
liekrawr
Liface
LiftedStarfish
lightswitch
lihsun
lijing
lijun
Likhan
Likoris
LilFlaneur
lilianmtzc
LiliHanna
Lillith
lilmerman
lily
Lily_at_School
lilygilder
lim
LimeGreenTeknii
limmy
Lin
LinaTamazight
Linda_Li
Lindoula
lindupindu
lindwurmkai
ling
lingomaxim
Linguahacks
Linguando
linguine
Linguist137
linguist1967
LinguisticFusion
lingvokrolik
lingxy
Linisdjxm
Linking111
linli101
Linlinwei
linst12
linzilyu
lio
lioil
lion_boniface
LionKimbro
lionliu77
liori
lipao
lirpa
Lisandro586
liseteja
LishaR
list
liszt
litchi
lite
Lith
liting
litong18
LittleBoy
Littleboyshanmu
littlejohn_75
LittleKafka
littlemoonfishy
LittleWhole
Littoral
LiuJL47
liuxiao
liuzhongjun
Livonor
liwan1208
liyongtao
liztrigger
ljradio
LK
llluyt
LMJC001
lnanderson
lnvq
lochiwei
Loene
loghaD
lohnesinpr
loins
lojbanist
lokria
lolawesome65
lomy1988
lone_star
Lonely_cup_noodle
lonewolfie
longtruong
lookcloser
loominade
loonaOT12dalso
loongtion
Lopes1801
Loquer
lordbasil
lordfrikk
LordJim
lorenzocabrini
lorx
loSqual
lostmindRH
lotfi
LouiseRatty
lovasoa
Lovedino
lovermann
LoverofEnglish
LowCodePlatforms
LowMemory
lowteq
lp233
LPo
Lrdwhyt
LSDuigi
LTcreator
Lu
LU_Taita
lua
luafyn
luca22
lucabattanta
lucas69
lucas979797
lucasfr
lucasjl
LucasLarson
lucasmg123
LucasRibeiro
lucasrocha1
lucatortuga
luchfilip
luci
LucianLaFleur
lucianolopes
lucifergo
Luciferous
Luciosp
luciussulla
luckymaxwell
luckystar
lucyarias
LucyDee
ludoviko
lugal
LugoIlmer
Luiaard
Luigi
LuigiRJ
Luis25011961
luis_zimermann
Luisbugarin
LuizAugusto1764
Luk3
lukaszpp
LukeJD
Lukenji
Lukespamla
Lukman
LukuTesau
Lumi
Lumi_alt
lumimi
Lumo
Lumpawurump
luna
luna_moonsilver
Lunar
Lunaris
lunarr
LunarRobe
lunatic
lunazawa
lunchmeat317
Lundian
lunefumet
Lungwort
Luornu
Lupuro
lurgist
Lurid
lutao
Luthien72
luthorl
luwenzhuo
luxdelumine
luyulcu
lvxtrm
LW
lweendela
lxmmxl56
Lycidas
Lydia
lylalingarcia18
lynguist
Lynn
lynn2012
lys1123
Lyte3000
lzydsb
m0ya
m1224090
M1dx
m_khidesheli
Maasikas
maaster
mabster
MAC
macaboy
MaccAodh
MacGyver
machisma
Mack
mackay
macromonas
mactrey
mad
Madekube
madghis
MadHatter
madhatter5
madhukannan2006
madison
madjid777
madoromi
madvomon
MadWithMusic7
Maelstr0m
maesro
mafuyu
magadi
maggiesq
magicalrpetz47
magick1
magiquai
MagisterTyrey
magnetic0332
magneto2a
magnificentgoddess
Maguro
mahannah
mahatidouma
mahdi
mahdigol
mahdikalantari
mahdiye
mahendra
mahir256
Mahmud
maidodo
MaikM
mailohilohi
mailtotib
maina
mairovergara
Maisha
maiya
maiyag
maizewen
majabezjaja
majidbabazadeh
mak
makarov
makeshiftman
maki
makija
Makx
malafaya
malaili
malak
Malape
Maldito_Aficionado
malevolent
Malika
malinef
Malko66
mallardreax
Maltherion
mamat
mamdohmohamed
mamduhi
Mamed
mamoon
mamoruo
mamushi72sai
Mandalay
mandel59
mane
Manezoid_PQP
Manfredo
mangelojac
mangie
mangle552
mangodurian
manion
Manishgupta1015
manjar
Mankle
manlytoaj
ManuelML
manuk7
Manukavina
mao
maolek
maomao
maple
maqnus
mar0ja
Mar1L
marafon
Maralula
marauder016
marcb
marcelolopes01
marcelostockle
marcika
marcj794
marco87
marcospcruz
marcosruben
marcp
Marcus_T
MarcusAseth
marcusps
MarcW
Marek
MarekMazurkiewicz
Margie
Mari
mari36
Mari_Taguchi
Maria_E_Ward
marianvasile
marienow
Marieta
marifin
Marigold
MarijnKp
mariko
Marildex
Marilenium
marilynbg
marinelratio992
marinoli
Mario8286
marioo
mariquet
Marisa
Marissa
maritza
mark1003
mark929
MarkiPairPliers
Markiplier
markknez
markmurphyt
marko
markpalmer
MarkPrice
markwestcott
Marlena
marllboro06
marloncori
MarlonX19
Marqasa
Marquinho
Marshmallow
marshmallowcat
marshrutka03
marsovka
Marstell
martelkapo
martenh
Martha
martikkk
martinhe543
martinhr
martinmartin
martinnicholson
MartinShadock
martjenk
Martka
maruchi13
maruf89
marupiter
marvinibahs
marvinibahs2020
marvinsalazar
MarvinSalazar777
mary_s
marybel
MaryJ
marylanskie
Masa
Masahiro
masamimendo
masaragiovanni
Masatami
masayu36
Masensen
masgun13
mashi
Mashuruzu
Mashuu
masiver13
maskedmurader
Masnuti
massarelli
MASSfisher
Massi
massin
Massin04
mastanabal
masterjames
masudhasan232
masukumoetene
masumi
masumi052
Masusu
masya
matahari88
matchai
matecro
Mateon1
Matheus
matheushjs
matheuskc
MatheusPese
MathKay
mathmad2008
matildemaal
MatiosDD3
Matrix29
matsu712
matsumurae
matsuteo
matt
Matteusmauritz
mattezell
matthemattical
MatthewChriswood
Matthewsean123
Matthias
mattlb92
mattmittelman
mattpbooth
mauersegler
Mauricio
maus07
mavaddat
MaVi
Mavry
max03
Max101
max1ders
Max_Hydrogen
Max_San
Maxaten1
Maxence
maxiadam1
maxine
maxkoryukov
may
maya_
maya_jura
mayabe
mayahueli
Maydanozz
Mayday
maydoo
Mayk
Mayo
mayok
mayon
Maysarat
Mayu172
mayun
mayutaka8985
mazztech
mbcrack016
mbm
mbtott14
mcadagio
mccarras
MCcommand
mcdanieljosh50
McDutchie
mcelaj
mcfs
McMeao
mcord
mcq
MdMV
Mdshahjahan
Mdvalliant
meagle5
meanderingpolyglot
mecasa90
Mechelle
mecheng
MecklyBver
Mediabat
meerkat
meetrice
megafanat
megamanenm
megaton
Megz
Mehdi
mehdi_xterra
Mehrad
Mehrdad55
Mehrdad777
mehrzad1972
mei2778
meidan
meiko452
meinung44
meirad
meishi
Meksems
mela
melajue
Melang
melaya_520
Meldrew
Melimelo
Melina_C
melisa
MelisJ
melisszr
melo497
melodiouschaos2
melolsus
meloncurtains
melospawn
melsev
Melvaloock
Melvin05
MementoMorie
memmly
memries
menaud
mendel
Menschi
menyo
Meow
meow88
mercen
mercindustries
mercure
Meri
meri_aasha4
meriaasha4
merias
meric
MerkinMuffley
merlin
mermaidmiho
meropi
Meruert
merveekeskin
mervegorus
mervert1
meshatech
meshbags
Mesmeric_Moon
MessDjaaf
mesut37
mesutb
Metalcape
metalserfo
metcaslix
metehangunes
MethodGT
meti420
metinyurtbasi
meursault
mexicanhere
mfabian
mferrer0000
MFKanisky
MFS
mfschiavo
mfw
mgrace
mhattick
MHB
mhenderson5
mhertz
mhr
mhsary
mhulbert
mialiesperantistas
mianbaobao
miaojiandao
michael_skidan
michaelkyb
MichaelOpdenacker
MichaelS1
michaelstercero
Michaelus432
michelnialon
MichelTesmon
michikon
michu
michu3453
mickel
Mickey
mickey86
microcode
Micsmithel
Midix
midori
mieru
Mieulon
miflhanc
migeels
mightyscoopa
migl
MihaiPopa12
miharbi
mihir123
Mihok
Mijinnko
mikanatsu
Mikarific
mikazock
mikazuki
mike10017
mikecash
MikeDee
mikeee
mikehenrty
MikeInLA
mikekchar
mikel
mikeprit
miketheknight
MikeV
mikhail_dvorkin
mikkadegatto
miklandr
Mikomalik
mikomz
Miktsoanit
miku
mikulthegreat
miky
milamber
milana
Mild
MildSenseOfDoom
Milenka
milestones
milkyway2313
mimi
mimosawang
minatsou
mindfroggery
mindy
minekai
ming2553
mingri
mingzhouren
minha
minmin123
Minorojo
minshirui
mintytea
MiracleQ
miragejp
miravalles
miren
Mirena
MirendaBABY
Miri
Mirian
miro
mirorakonto
mirrorvan
miry
MisaelG
misaka14
Misaki
misao09
mishiki
misi2991
MissGuri
misshii
Missy_Hissy
MisterBrown
MisterTrouser
misumi
Mithridates
mithrinn
MITOCHONDRIA323
Mitsukii
Mixtli
Miyamoto
MiyaUna
miyumi
Miznia
mizuiro
mjordan
MK
mkacfr
mkpoli
ml_tatoeba
mlillie87
mmcstorage
MMi
mml
mmorton
MN
mng
Mo5555
moarplease
mob
mochico
Mochimochi3
modelqueen13
modjo
Mofli
mogeyama
Mohamedzakaria
MohammedShaneeb
Mohiisalih
Mohsin_Ali
moira
MoisesRDL
mojeanin
Mojo
Mokurai
moliapo
molls1889
mollydot
molnarorso
molokidan
moman
momomonkey
momowuwen
monahxo
MondCivitano
Monde
mongsae
Monjali12
Monk
Monroe
monsen_sanang_ai
monsieuradams
MonsieurTRISTE
moodz
mookeee
moonhouse
Moonlight
moonoops
moorishlinguist
mopo_ukkeli
moracia
Moramira
morbrorper
Morg
morganlmallory
Morgengrauen
morgyn
morningstar
morrent
Morse
Morsy_tatoeba
mortalis
Mortyy
mosi_ESPOIR
moskbnea
moskytoo
mostafaomar
MostAssertive
motaamel
motico
moto
Mouguias
moujahid
mountaintree
mouseburglar
Mouseneb
mov0021
move0423
moxy
mqd
Mr_Tombs
mr_vile
mramosch
mraz
MrBaman
mrbl
mrbunnydark3
mrdax
Mrdrumjunkie3
Mrew2Vier
mrillgrill12345
MrJuice
mrkalling
MrKru
mrmriad
MrOhno
mronyszko
MrPloeger
Mrpopo
MrPro
MrSener95
MrShoval
mrt6
mrtaistoi
MrVhek
mrwednesday
MS
ms_haze
msami
MSartre
mschmitt
mseifert
MsEmma
MsFixer
mshahriarinia
mshins0925
MsHollowfox
msjvenegas
Mssan
msuantak
MSullivan
MSWindowsinside
MT
mt783
MTC
mtcmcg
mtdot
MuadDib
muatik
mudri
Muelisto
muggies16
Muh_lchgr
muhamad13
Muhammed_abdoon
muhanadabulela
MUIRIEL
muitoazul
mujtaba
mukti
Multidrive
multlingvisto
Munia
murcia
muriloricci
murilozanini
murr
Murteza
musaAzuna
musatkin
musclegirlxyp
musgndz
Muskwalker
Mussie
Musso
mustafa836
Mustafa_
muta
mutarjim
mutskt
Mutusen
mwgamera
Mwiggins
myadzel
myang
myblessing
mydogisfast
Myeir
mygez
Myi
mykolas
Myrabellium
Myrano_
Myria
mysalamat
myself
mystertee
mystic_
mysticalgod
mystixa
mywuhuaguo
mzmzmz
mztae
N00t
n1human
n1ls
n3
N30HRTGDV
Na_Ly
nabeel_tahir
nabyspi
nabyspi3
Nadialene
NadiaMar
nadsat
naganogreen
nagoyablue
naikodemus
Naina
nairbv
Naityahia
Najeebullah_anh
nakaharan5
NakaharaSensei
nakazawa
Nakim2019
nakinyan
NamaeNoSaikuru
Namikaze
namikiri
Namitchan
namu49
nan10203
nana2capriccio
nanananayon
nanbanjin
Nanci
nancjo
nancy
Nandixer
nanioitte
naomgabo
naoseidenada2018
NappeunKkum
Narda
nardsSantos
narnar
Narumi
narunaru
nash
nasirbal
nasirusman
Nast
nastasime
NastyaKayokhtina
nata23
Natan
natema
natexh
NathanJohnson
Native77
NativesAlliance
NatsuDonkey
natsume
Natsumi
naurugott
nava
navabi2004
navi
navigare
naXa
Nazar_Durdiyew
NCC1701
NChan8
ndrewg
neaolee
nebby
neco
necoyangi
nedim
needaworker
negativeclock
negichan
neil
neilgrey
neko285
neko85
Nekonari
nekouma
nelli14
nemesis
Nemo
Neniom
neofight78
nepeta
nergis
Nero
neron
nerveimpulse
nesiax
Neslihan
neumannhci
neurogeek
neutralpoint
Nevado
nevergetup
Neverin
New_Tat_User
new_world_order
Newavok
newkome
newt
newton
newton55
newtonlkh
neximus
NextMessenger
nexx
neytiri
ngbaanh
ngdongit
ngimoel
ngkhiem
ngoomie
nguyenh
nguyentuvuong
nhanquinho
nhonha2005
nibuen
Nicacioh20
Nicat
niceguydave
nicholas_martin
NickBK
NickC
nickcorrado
nickitolas
nickrobson
nickyeow
Nicolas73
Nicolas_Raoul
nicolasa555
Nicolask
niconiko
NielDLR
NigerianSmiths
nihonjin
Nihonjinn
Nihonkage
nihonokage
niiiico
niisar
nikacchi
nikainscotland
Niki_Pechlivanidi
nikitakit
NikiTricky
nikobi88
Nikola123
nikolayfedorovv
nil98
nile45
nilesrogoff
nimfeo
nimmi
nimrand
Nina
Nina_1A
Ninche
ninefi
Ninja
ninthfantasy
ninuzzo
nipbud
niq
Nirmaz
niroshan
Nisa
Nishikigoi
Nishin
nita_hun
nitedemon
niu_global_tourism
Nivealsedulo
NivethaSri
NixGerit
nizoverdulo
NizzanCohen
Njohnston
nka07
nknight
NKTC
nlin1
Nm
nmilka
nnaffu
nnnnnnnnnn
NNON
Noah
NoahAB
noahall
noani
noava22
Nochime
NoDupond
NoInkling
Noisemaker
noitartsinimda
Noitebranca
Nolantm
nolongerhuman
NomadSoul
nomsequitur
nongvutha
noniq
nonong
nonymus1
noom2002
nootley
nopelm
NoraJae
norimann
norveeg
nosa_manuel
nosabe
nosh4
not_yet
notabene
NotApplicable
Notchy
notobelieb
notrwanda
Nouran1000
noventium
noxend
npc
npes89033
npvojtik
nsharp
nssaitoh
nszandra
NTD
nthkmf
ntsereteli
nubok
nuclearmaple
Nudl
nueby
Nuel
Nufel
nullsoul9
numsgil
nurendra
nurlanaze
NurseMeeks
Nuschele
nushin
nut
nuthaven
Nvd0_0
nvt123
nwah
nwt
nxvjjang
nyampo
Nyans
nyansern
nyfikenienstrut
Nylez
Nyoman
nysjisi
nysnamovois
nyspiceshop
Nzak9
o_o_l
OA
Oaphs
oaruish
Obado
Objectivesea
Oblivious
obracadabra
obsama1
obsessed_polyglot
OCDALYS
ochern
Ocie
ocirne
OCORCORAIN
octobaguette
Odanak1811
odango_daisuki
Odelaine
Odhran_Gwydhenn
odien16
odiernod
oerken
offdare
ofxxx
oibole084
OjisanSeiuchi
OJR1
ok_alp
ok_jp
Okidokay
okja
oksanask
Oktopusek
OkumuraShintaro
olafurw
Olan
Olcyx
oldfashioned
oldold1973
Ole
Olenka
olgalu
olia1204
oligophile
Olisoul
olive_wang
OliverHughes
oliveroil
olivier
oliviya
ollie
olof
Olya
olyalya
omar23
Omar910
omawarisan
omerfarukckmk
omeritzics
Omeritzics1
omfgitsasalmon
omi31415
omidadab
omidcat2004
OminousEagle
omiros
OmkarM
omniglotman
Omnivoro
OmNomDom
omri
ondal30
ondo
one_line
oneconor
oneweirdangel
onie23
onkobo
onlyenglish
onurg
onurtombalak
onyxite
ookii_risu
Ooneykcall
oooo3
oowowaee
op78723
opalandwoof
OpenSystemenHOGent
Opiejay888
Optimisto
or5708
orafresh
Orane
Orange
orangeart
orangebox
OrangeFruit
OrangeTart
Oranje
Orava
orbpic
orcrist
orge
orhanguzel
orhankemal
origami10
orika89
Orion
orion17
orionthehunter
orlandel
Orlandoarturo323
orti1997
oruam
orycteropus
orzage
orzechowski
osakaben3000
Oscar48
oscargatto
oscarguille
oscarpi
Oscarschuller
oschwimmer
osdedicados
oskar
OsmanOmera
OsoHombre
ospalh
osprell
ostrich
Ostrovska
OtCzarnyKot
otherwise
otterbaskets
Oudjehani
ouitroisheures19
ouyangxinwei
overcooked
owlielovesbooks
oxalis
oxioxigen
oyd11
ozgeakd
ozidra
ozkozturk
ozzie
Paabel09
paadraab
paarspaard
pabik
pablocg
pabloignacio
pabsango
Pacific
padrewill
Pain
PaisanoUSA
Pajer_Boro
pakim249
pallorwag
Palores
pan176
panagoa
panamicua
pancakeparfait
pancaketurkey
pandaaa217
pandark
Pandista
pandrecespedes
panglossa
panini_head
PanShiBo
Pantelis
panxiao81
Paolino
papabear
papago
paper1n0
papersaltserver
paperwings
papilichasisto
paradoxa4
Parallax
Parasysciamuiri
parheliu
parishegaru
parkangie23
Parmeet
Paron
parpar
Pars
particle
pasrreeine
passa97
passionstrings
pastelite
pastvu
Patautista
PaterAeneas
patgfisher
pathem
Patissier
patpat
Patpat44
PatrckH
patricedenis
patrickhofmann2001
paula_guisard
pauldhunt
PaulHat
pauliij
paulina
PaulLambeth
paulomiziara
PauloSamuel
paulosilas
PaulP
paulstiles91
PaulTheRoman
pautroncosom
PavelB
paxvobiscum
PazEr
pbannerman
pchamorro
pckv
pcmill
PDotAlex
pe_chan
peachiesjunk
Peanutfan
Pedraam
pedrocga1
pedrolima
pedromarques
pedrowood
pedzi
pegah
peibolvig
peipei
pejcinovick
pekerappo
pelaez
pelwan
Pema_Fox
pencil
penelope0707
Pengaterch
pengpau
penguooo
Penny_Bo
pentaxxx
PentheusPuddleglum
pepasepar
pept
PERCE_NEIGE
pergpau
perry
persian
personalnotes
personny
PeteG00
Peter15
peterius
PeterMillar3
PeterMontgomercy
peterngor
PeterParker
PeterR
peterschwammy
petersmr
PeterUKBR
Petrarch1603
petrolukasido
petterha
Pfirsichbaeumchen
pftest2382785
phantomslikeamofo
Pharamp
phasmida
phatiwershi
phcavelar
phelcq
phenomenol
phikhanguyen
phil9064
philo_phineas
phiz
phoonaz
phrasemix
phuc
pia29
PiaKorvo
PickleMan_5000
PiediNudi
Piero
Pierre
pierrephi
pierrka
pierrot105
Pietpetoors
pig8322
pigeonenglish
pika0729
pikapika200
piksea
pileswasp
pimmhogeling
pinaxe
Pincenoire
Pineapple
pinfano
pingpang
pingpong_pchk
pingsam
PinkBook
pinkfreud
pinkmoon
pinkmpnster
pinkymahoney
pinkyshoes
pip
pipus_net
pirografia
pirytm
Piteris
piterkeo
pititnatole
piwi
Pixel
pixelka
pizzigatto
pj95
pjer
pjh203
pkill
PlaguedPixel
plaidchuck
Plangam
PlavoniaTrotsky
pleidian
pliiganto
pllim
Plodder
Ploomich
plover
plumblossoms
plupr
Plusquamperfekt
plutowu
pms3335
pnberk
pndyjack
pne
pnnaeem
pochy
pocket_lab
poco
podcast
podsulnuxfilia
PokeGamers
pokeonimac
Polgar1
Poliglotski
polita
polm
polna
polski_ren
polygon
polyhecksglot
PolyLinx
ponisio7
poogle
popball
popolady
Popolon
Popop
Porcorosso
porfiriy
Porronett
Positroniczero
postacinedim
posxo
PotatoeII
potatoindespair
potatosoup
pouet
Ppjet6
pqrwte
pqs
Prabhat
Praeshock
prajdzisvet
Prakash_Baski
prakhar
pranjal710
PrasantaHembram
pratheepr
prdx63
pricemar
primitivo
princes21
princesamee
princessfairy45
PrincessJin
Priyesh
procroco
profesora
ProfessorAntonnio
ProfessorGiraffe
ProfoundManifesto
Profpatsch
Pronabjyoti
Prophete
protondonor
Proxima5
Psou
pstamato
Psy
PsychoBear
psychoslave
psykomies
psyntium
ptitan
Ptr
pttxi
PublicDomainRecipes
pullnosemans
PulseDS
Pun_intended
puppetshow
purehearted
purichan
purple_ice
purple_pulp
putyika
pvcweb
pvn2k5
PvtMarc
pwang
PWRWR
pyeman23
PygmyAlpaca
pyn
pyrachi
pyrat
Pyrimadine
pysmatic
QAberrant
qahwa
qana
QaraQoyriq
qassim010203
QAzaqQA
qazz0003
qcomplex5
qdii
Qian
qiaonasen
Qibli
qislam
Qiunn04
qiushu
QJTX
qmak
qpuffs
QQJoy
qqoen
QRJ700
qsanta
qslg
Qt
Quabazaa
quagliarella
qualiaa
Quazel
queenie
QueEugGS
QuentiBc
Queserasera
Quetucrois
quickfitter
quicksanddiver
Quielin
Quilombola_Knight
quinnelope
Quique
quirkyowl
Qulennings
qumokun
quoctrong018
Quonpi
Qvadratus
qwerly
qwertydiy
qwertzu
qweruiop
Qwiplaino
qwoat
qwopsno
Qwtalbna28833
R0b3rt0
r3cca
Rabbit
rabblerouzer
Raccoonwao
rachaelannebrown
rachie
rackam
Radek
Radical
radiochu
rado
radub
radubradu
raeldor
rafael8243
rafael_cs
rafaeld4
rafaeldejesus8199
RafaelM
rafaga
Rafeind
raff003
Rafi
rafieyan
Rafik
rafiurster69
rafmagon
ragazzobravo
raggione
raghebaraby
rahim
Rahmi
rahul2612
raihana
rainbow
rainbow4us
rainbowcake
rainbyte
RaindeLion
Rainnye
rains_and_shadows
RainShelter
raizaxyl
Raizin
rajib
rajulbat
rakuda
ramanirudh
rambolicous
ramen
ramen_icastico
ramenro96
Ramiav
Ramona
Ramses
randeepxsingh
randomdude
RandomGirl221b
RandomIDN
RandomUsername
randykomforty
Rani
ranmaru
ransah
Rantanplan
ranwise
raonicalias
raoulduke813
raphael
raqreqentba
raquelmena
RareUser
Raringo
Raseena
RaspaKrusto
Ratat
ratatat
raton
Ratsuke
raulopezb
ravas
RavenGuardian
ravensfeather
ravensique_
RaveRat
raverouge86
ravisave
rawdatadaniel
Rawrren
raychsy
Raymondmyman
rayshih715
razbijati
Razmikb
rbbrbb
rbrtk
rcakil
rcdroid
rchase
rdgscratch
rea92
Rebeca
Rebecca
rebeccadeho
reblica
Rebolicas
rebrafi
Rector
redcat
RedInkstone
Redmanskiy
Redwars22
ReeseRivers
Reesi
regambit
regisb
reif0nalself
Reiha
reiji
Rekholder
rekrutacja
relaxchinese
Reletr
relily
reminiz
remline
remo
remod
ren
Renatabdias
rene1596
renem2185
rengoldovna
renhei
Rentaro_YOSHIDUMI
Renzonokuken
Reonaato
reputation
restcoser
retr0ra1n
retrieval8717
reubengrant6
reubsboyd
reureya
reva12
revoluson
rex13
reyaln
Reza_
reza_faghany
rezgoljan
Rezzoc91
Rezzonance
rfo55oliveira
rheotaxis
RHF
rhodges007
rhus
rhys_mcg
ri
ribel
Ricardo14
RicardoFoxx
riccioberto
ricfolfez
RichardTokyo
richke
Richom
richwarm
rick0218
rickinalbi
rickjiang
RickShaw
ricky
RickyDT
Rie1023
Rie9533
rift
RightPattern
rike
Rikkel
Riko
RikudoSenin
rikugunntaisyou
rileyphone
Rime
Rinrin
ripplecake
RipTheJacker
risewithelsa
rishimahope
Risk
Riskemulo
ritsuko
ritualesatanum
riumutu
rizkisaid
RJH
rkkondo
rkqb
rks
RM
rmateo
rmccar1
rmdas
rmgao
rmhommedis
rmorgansizemoore
rncwnd
RNobleman
Roaming
roaxx92
robbar42
robbieheslop
robbinorion
robert1991
RobertHoca
Robertpaulson
robertroberg
robespain
robingaspi
RobinS
RobinvanderVliet
robmen
robo731
Robomb999
robot_fury
RobOwenKing
Robroy
RochaAr
rocharex1
rock_pups
rockelle
Rocko
rocky6959
RockyLee
RockyRocky
Roddern
rodolfo333
RodrigoBarros
Rodrigopredja
Roedgroed
roeschter
Roggy
rohahtiio
RoiOfTheSuisse
Rok
rokii
rokii9
rokito
rolodophone
Ronaldonl
ronin
Ronin1134
roobarb
Roomba_Unit
roquet
rosa_chinensis
Rosaburgs
RosaMariaH
rosbif
rosellek
RoseTech
Rosijupon
Ross0508
Rotor_AU
Rovo
rowansky
RoyalBee
royhuggins
RoyTek
rozsarozsa
rpg
rpglover64
rpietri
rpm2008
rramphal
rsankarpillai
rsarias
rsd0324
rtnF
rtomharper
RU
Rua
Ruben
Rubrick
ruccini84
RudeGuyGames
Rudzielec
ruealexander544
ruicong
Rukkee
rul
runawaytiger
runforyourllife
ruotsinkuningas
rupledo
Russ8
russell359
Russell_Ranae
russjohnson09
RusVictoric1993
ruth_tatoeba
Ruthdq
ruyl
Rwmpelstilzchen
rwsoley
RxMTH
ryankoz24
ryanl321
Ryanquinn95
ryanthewired
ryanwhiting
ryanwoo
ryanzer
ryjkd
rymor
ryosuke
RyosukeTaniuchi
ryq1212
ryryry
RYutaka
ryuwryyy
RYZIGER
S01
s0m30n3
s_b_
saasmath
saba
Saban
Sabe
Sabine00
sabluck
sabretou
sabri3296
Sabrina28343
SabukHitam
sacredceltic
sad15
sad2
SadeceTurkce
SadeN
sadgravy
sadhen
sadiavt
Sadlee
Sadness
sado
sadtoots
saeb
saeedveradi
saekishinya
safa
Safari
saghdullayev
sahilkhan
sahink
Saifdahani
saiko
saillier
SailorMoonFan
Saiwei
sajid4656
sakaya
sakifan
sakina
sakshi
sakslane
Sakuharu
sakura12
SakuraSound
Sal66
saladin
saladworks
salahvh
Salem
salikh
Salim
Salim789
salonz
salpfish
SalsaVioleta
Salt
SaltysChips
salutony
saluyot
sam
sam4
sam_m
sambuko
Same
Samer
Samghost
samgurt
samir_t
samlaf
samrl17
samtanidalip
samueldora
samuelgilman
samuraiseoul
samypersian
sanafarooqui
Sanaseppo
sanatanjyoti
sandra1305
sandratheresa
Saney
sangelo
Sango
sania
sano
sans
sansa
santosh
saorsa
Saponutti
sapphrein
saradayo
SaraEissa
sarah
Sarah_6669
sarakabocha
saran
saravilla922
saray
Sarchia
sarefo
sarhang_3k
Sarit
Sarita
Sarita2020
Sasan44
sashaitanya
Sashka
Sassyj
satez416
sato9
Satori
satosi
satsu
satsuma
saturo
Sauerkraut
Saumya
sava
Savannahch
savella
saverius
SavvyT
saw_666
Sawara
say123
saya_otonashi
sayment
Sbgodin
Sbm3
SbrAkr
Sc1ence
ScarsAndStripes
scaui0
scheherezhad
schidu
Schierbeck
Schiller
schlagermanx
Schmutti
Schuager
schur
Sciapan
sciberc
Sciuro_Kvar
scoremissvee
scornfulpen
scorp09
scorpione24r
Scotland
Scott
Scotth123
ScottPF
scottr
scriptin
Scriptor
Scrtbook
Scruffy
scrungus
sctld
Scuba
scylla
scypher
seabass
Seael
seagrif
SeaLiteral
seanbeeson
seanc
SeanSexton
sebCurti
sebek5000
secnyt
secokit
SecondInstance
secretkingdom
seda
see
Seek
seeker
SeeVogel
sefersaatci
SehrGuteUebersetzung
sejb
sekhar
Selami
Selcuk
selcuk83
selcukbasak
Selena777
Selenyt
Selim
Selina
selpahi
seltsameseeds
Selyan
semih71
semmmasa
sencay
send2dag
Sendou
senorsmile
senryakun
sensi
SentemceHeIp
seoetung
seohkna
sepidehakasi
septemberrr
septianw
Septum4534
serach
Serafettin
Serafin
Serag123
serapp
serbobosnacroat
serefsaid
seregas
Seren
serenaliu
serenbay
serendipity42
Sereptie
Serg_K1ng
sergewa
sergio
SergioChemist
sergiomelo
Serhiy
Serrot
Serujio
Serveto
serxan
sestersparrow
setagaya
Sethamajig
Sethlang
sethwp22
setite
Settler
seupessoa
Seve
seveleu_dubrovnik
SexualDoritos
sezerpicak
sfgdh
sfleisch314
Sglod
SGM
sgrapt
Sh12
sh5555
shabana1707
Shabn
Shadd
Shadow96
shadowsofpegasus
Shady_arc
shadyray601
shafiee
shagadu
shaheer
shahidali6
shaiju
shaima
Shake
shake0615
Shakyamuni
shami
SHamp
shang
shanghainese
shangkuanlc
Shangri_La93
ShaniceTomlinson7
shankey
shannonams
Sharaf78
sharavsambuu
SharonPritchett
sharptoothed
sharris123
shashank19gaurav
Shasmisha
Shawn666
shayan
Shazback
shea
shebai
sheepdog
shekitten
Sheldon9192
Shelley123
Shentorianus
sheodox
Shep7000
Shereen
SherryChen
sherryyyf
Shiawase
shiba80
shibaddict
shibeilei
shiboy
shifa
Shigure
Shiki
shilpa
shinigami016
Shining
ShiningGem10
Shiomizukidesu
shiosai1031
shipperspice
shirayuki
shirgoldbird
shirley_davis
shirleyleee
shirlli
Shirokumaotoko
shiruchi
Shishamo
shishikyuu
Shishir
Shishlak
shitsurei
Shivangigupta2407
ShivMantra
shizel
shman613
shmo
shmoo22
Shokie
shortiiboy
shotgun99
shou
shou1984
Shounen
Shoyren
Shredder
Shrenoctal
shubhamd
shuhaibpps
shuhratullo
Shujinko
shuk86
Shurale
shusseki
shuuzui__i
shveta_f
shwinnebego
si
si_lud
Sibelius
Sicaria
sicerabibax
sickan
sicsoc
sidchem981
siener
Sifaks
sifhg
Siganiv
sigavax
sigfrido
siggg
SigmaDelta
signalzero
sikmir
SilasNordgren
silence001
silesian
Silivrin
Silja
SillyDonut7
Sillyflame
Silvanka
SilverBaby
silvermane
Silvestre
silviannna
silviez
silvioricardoc
Sim5634
simaran
simon86m
simonwilmes
Simoon
Simplemind
Simply_Sardine
simranbansal
sinakd
sinanbilek
sinatra
Singaravelu
singetak
SinQisqe
Sir
siranis
SirCourgette
Siria
Sirimiri
Sirio60
siriusbb
sirpoot
SirZX
Sisial
sismic
sissima
Sisyphe
Sisyphe_heureux
sithu015
sito_jaxa
sivelock
sixtynine
siyaad
siyanapavlova
SJPotter
SJStone
ska2
Skai
skanne
Skaty
skellyfish
Skie
skillmer
skilsholm
skodaoktavia
skrillex
skutieos
Skvodo
sKy_
skylarking
skylight
skyner
Sladey
slahatuvelli
Slam4
slampisko
slasherkidx
slashslasher
slats
slava_sh
slavlangs
slavneui
Sleekkat
sleepcows
Sleepyscreen
SLEET
slegros
Sling
slist
slivercat
slo_oth
slomox
slooth
slovakia25
slyfin
smacu
small_snow
smalleye86
smallsmiles
smarisbird
SmartVisionSchool
smdean
smertcan
smilekostik
Smiley72
Smoky
smomo
smonff
Smorrs
smz
snailp4el
Snark
sneijder
sniknejam
SnipsyStripes
snl
snmn_9188
snn
Snout
SnowWalkerJ
snowxvi
SnowyDoll
snsk
snyder34
snyderdm
so186
sobhawisteriaa
sobr_vamp
sodajuice
soderstrom
Soesoe
SofiaLee
sofiamarkarian
softtoffol
sofwath
soheil
Soheylas
soilblue
soj4l
Sokario
Sokario988
sokhanh03
Sokian
Sol
Solana
soldier
SoleilDJ
solejar
Solid_Rock
soliloquist
solkan
solor
solsikkeris
Solurix
somberlain
SomeHungryBois
somekinda
Sona
Sonata
Sonaza
Sonix
sonming
sonokta
Sonoriuxo
sonrbfaq
soobee620
Sophizzle
Soraikosan
Sorasama
Sorcien
soredewa
Sorgan
soridsolid
sorpaas
SorrirBoy
Sosso
sou
soueihin
soulofwarrior
sourcaramel
Source_Benedict_1921
Source_VOA
Sourdough
southern_summer
soweli
soweli_Elepanto
soweli_nata
soweli_Tansisi
soweli_Wasona
Soyadonis
space_badger
Spacenut
spaiku
Spamster
spark
Spectral88
speedwell
spenceryonce
SPENSER
spesific
Spheniscine
Spiky
spiritofwonder
SPJW
spockofvulcan
sportsfreak
Spraaksugen
Sprachprofi
Sprachritter
Sprakify
spudrucket
sqrk_
Squarerobot
SR
SRF2806
srovorake
SRP
SrTortuga
ssc73
ssgauri
SSibelty
SSquared
ssss4444
ssvb
stagos
Stalwartlover
stancollins
stanyas
stao
StarinaWilli
StarryArkt
STARST666
start
starzykj
stb
stebert
stebnbr
steborce
SteCymru14
stefairy
stefanemail
Steicxi
stekosan
StephenCase
stephenmac7
stephenmk
steve
steven1995
steverules123
stevesanterre
Stohlberg
stoise
stomasz
stoney
stonyn
stoopeedhooman
stormy_clau
strangeanalyst
strangequark
strawberz
street
strickvl
StrikerFX
StrugglingToFrench
Stuart
stuartcarter
studybrick_samuel
Stuhr
stupiddog
StygianMist
subbeena
suborna
sucre
Sudajaengi
Suelida
suenos
sugirajj
sugisaki
sugoi
sugoida
sugoisensei
suika
Suiseki
suitchic
sukanyahans
sulfate0082
sumanthegde
sumeyye
summer
Sumyjkl
Sun
sunandita
sundown
sunflower
sungkhum
sungur
sunislife
sunlight2020
SunnyKim
SunnyMoon
sunnywqing
Sunshinemy
sunsmudge
Suntooth
superbolo
supercereal
supercoolbeas
supercoolbeas30
superdenden
superfrog42
superlearn
superlove
supermarinete
SuperNerd9
supplementfacts
Sura
sure
surencko
Suresha
Suroosh
SurreptitiousLemons
susaneb
Sushiman
suu
suzailirok
SUZIE
Suzumeya_Meiya
Svalbard
svarga
Svetislava
svhschinese
Svira
svoyer
swagner
Swalis
swatin
Sweatled
Sweetcheeks12354
sweethoney
sweety
swgoldwood
Swift
Swindler
swingman57
switch
swolesuki
swyter
syammohan1512
SydneyDon
Syfogidas
sygs4mp
syllablestalker
symstym
synjoo
Syonide
syshko
sysko
SyunSei
szaby78
szago
szeretlek
szilvia
szilviez
szivike
szvx
szymonk
Szyra_nn
t_hbilgin
Taam
Tabasco1999
tabidots
tabiste
tabular
tacbac
Tacky
Tadafumi
Tadeusz
taeekss
Taibouche
Taikian
tailinks
taisanboku
taiyou
Tajfun
takachan
Takashi
Takato
Take32
takimoto
Takirabor
Tako
Takuma
Takuya
talanchuk
Talawaman
Talca
Talisman
Talonmalon
taltos
Talwit
tamahome
Tamajeq1286
Tamangolang
TamaraMinasian
Tamark
tamas8352503
tamayura
Tamazirifyt
Tammmasss
Tampio
tamsanh
tamurt_taqvaylit15
Tamy
Tamy2
Tanaka
tanay
tane
tangereeny
Tango
Tangobango
tanguy14
Tanikaz
tannga1980
TanukiKun
tanulni
TanyaY
tanytan
tanzoniteblack
tape_ya
Tappity
Taras_Varava
tarasterisk
tardisgirl
tarim222
tariqu
tariro
taro
tarsier
Tartar
tas4w
TastiestofCakes
Tatar
TATAR1
tatemame97
tato
tato23bak
tatoeba_mb
tatoebaaround
tatoebaforme
tatoebane
tatoebaphil
tatoebashrek
tatoebater
Tatoebauser
tatoerique
tatomeimei
tatp22
TaTu
tatusp2011
Taughr
Tavat
tavin
taylorbr
taylorbront
taylortravel
Taysa
tazi
Tbilisshi
tbokes
tboronczyk
Tbrennan
TBuckley
Tbwtdb
Tc14
tchrspet1
tdes
Teangloir
teapot
Teashrock
teazle
Teboton
technodisney
teddo_kuruuzu
TeddyBearWitch
teejay
teek
teh
Teja
tekinosman
Tekn33k
tekne
tekochan
Teloy
telsfbay
Temir222
temlat
Tempoacc
tengooi
tennisers
tennismonix
Tenshi
Tenshi83
tentochi
Teodora
Tepan
Tereza
terminaljunkie
TerminusPro
terrylin328
terrynoti
terryos
terrywallwork
terseverseper_se
teruguw
teskmon
Tesorium
Tesseract42
testdog
testonit
Teteu80
teto
tetuan
TFO
TGKroening174
tgt
Th0th
Thadh
Thai
ThaisAmorim
thak123
thalitanjos
thana
Thanh
thanhba1
ThanhMinh
Thanuir
THANUJA
that_fairy
ThatHorse
thatrobotdev
thayne
The
The_Eyes
The_Gentle_Crow
The_Islands
The_Shrike
the_usual
The_World_Factbook
theachaean
TheAcHub
theachubpk
Thearkenterprise
TheBahi
thebigcheese
thechuff
thecooltrain
thedowntowncanon
TheDQN
theegyptian
thegayone
thegui
TheHendrik
theHydroLance
Them
TheMinion
TheNightAvl
Theocracy
Theodoor
TheodoreBrown
thepaperwings
theresiachen
therryan
therush
thesilhouette
thestargazer
TheSupernatural
thetzk
theupandup
thevikas
theyoungchemist
thienhoang15722
thirteen13_13
Thiziri7
ThomasFAustria
thomasn
thomasstrand
thomsmells
thorin
thorns
thowas
thrash242
threewingdinner
threnko
Thryth
Thsuom
thugje27
thuha0812
Thunderbolt
thunderbreak
thungo
THURET
thuthanh
thyc244
tianblr
TianLangQiQing
TibeThatGuy
Tibor0322
Tibor500
tibuurcio
Tickler
tieguy
tien_oroniel
tifhiggins
tigger
Tighra_tlelli
Tigre
Tigrin
tigro1973
tijlan
Tik
tikan0
tillyni
tilotilo
Tim
tim1452
times
timfyler
timgreig
TimidRat
timmartin
timmerix
timoteojohano
timsa
timsehn
timur_seber
timvox
timzf
tinacalysto
TinBreker
tingathy
TingBuDong
Tinhinan
Tinku52
tinnatay
tinowls
Tintomara
tinybat
TinyMarshmallow
tinytina
tiramisu
Tirifto
Tissi
titto98
Tiyachhauh
tiziri
Tizon
tj3u
Tjagotje
tjb1982
tjbaron
TJCinMaryland
tjmdejesus
tjwhale
tkr
tkwswims
tlatelolco
Tlustulimu
tmzg
TN
tnnglue
Tobberoth
tobjan
Tobsta
toby
tod
Todai123
togtog
togu
tohidk98
toilaf
ToinhoAlam
Tokeingah
tOkeshu
tokipona
tokochangirl
tokyomaths
tokyomews
tokzyk
tom0483
Tom12345
Tom13
Tom9358
Tom_Facts
tomalrussell
Tombaw
tomgodber
tomkun01
tommg
tommo
tommy390
tommy__san
tommy_san
tommyfang95
tommywastakenabunch6
tomn
tomo
TomSFox
tomsito
tomvanilla
Tomwtom
Tonari
toneg
tonrobson
tontonton
tonygonz
TonyM
tonymanga83
TonyT45
Topkek
TopMan
Tore
Torii
torishima
Toros
Torres40
tortuga
toshify
toterzsebet
totochka
totoroko
totpreussen
totsubo
toubairei
toughbird
Toutanmemtan
Tov_Fatykhov
Tower
Towhidn
ToxicFriu
tozka
tr54
TracyPoff
traductorazo
traeton
Trailsend
trainman
TRANG
tranglich
Trank
trans6
transfusion
Translate28
translatorjo
TrapezoidalMicrowave
tras
trau
Trebalor
tregx23523
treskro3
Tretiheall
Triathlete101
trieuho
Trillian
Trinkschokolade
TrioLinguist
tripbeetle
tritonka11
Triwizard
TRli
trochal
Trog41
Tron
trotter
TroubleTree
TROYE717
truando
trusti
Truthwatch3r
tsani
TsarNikolai
tsayng
tseivo
Tsetseg
tskat
tsole
tsp_2
Tsubs
Tsuguho
tsukimori
tsuyuri
ttaa
Tuan
TuckingFypo
tucm
tughandeniz
tulakalbeyo
tulin
Tumbuka_Arch
Tup
Turkish_Bible
turkishlearner
TurkishReform
turklehceleri
turnips
turtletonsure
Turtlewax85
tusharjoshi
tutawomen
Tutim
tuuli
Tux
tvindy
twacnvcoc
twentyplus
Twilight
Twisty_McMarx
Twity
Tximist
Txoria
txoriburu
txw
TxzK
TY
tyam
tyhn
tykzz
tylergillies
tylerschmidt
tyober
tzik
Tzung_hsien_Chen
tzutinghsu
U2FS
u4u40
ubarun
uberclimber
Ueltatoeba2014
Ugr
Ugur
uharish2017
uhasan
ukocum
UliDolbarge
ulitka
ulivo
Ullalia
Ulquiorra
ultiva31
UltraG
ultrasaurus
Ultronimation
ulumills
ulymarrero
ulyssemc1
umano
ume_ame_neko
umei423
umi_lucie
umidake
Umino
ummibrahim
umut243
UmutBalacli
Unaden
Unagi
UnbrokenHope
Underhill
une_monica
unhammer
Uniheld
unionprof
uNiRoui
unitedheatexchangers
unlucky1312
unobaya
Unomohito
unrelatedwaffle
Unserious
unsquare
untruth0423
UomoChina
upsidedowngirl
uptonpark1973
Uran
urbi
urgan
UrpleReen
urro
ursaminor
Ursetoli
urusahon
Urusai
urusu_tom
usagi
user
user0003
User105223
User106598
User110621
User132751
User13844
User140029
User172799
User19745
User22901
User4611
User5120
User55521
User5916
User59300
User61587
User65345
User66423
User66640
User66813
User67230
User69184
User72724
User73201
User77813
User81139
User82312
User83002
User83551
User84539
User87851
User87977
User92242
User93664
User95182
User97998
Ushcabob
usmaan
usmanmasaripov
Ussis
UsuarioX
usuyus
Utillz
Uwe
uxintro
Uyezjen
Uyturk
Uzantnomo
V3GT
V_Zmoova
vahanm
vaiakutuvalu
vaijiro
vain777
Val_lek
valeriiiiiiii
valestanov
valhentai
valie
valleybox
Valodnieks
valovski
VanadiumV
vanajasredhar
vanda_t
vandpatr
Vanege
Vanilla
varikvalefor
varjedag
vasanvrs
vashti
vastalto
vatsal228
Vaz1500
vbkun
VCatmur
vdogamr
Vee
vega12
veganesta
VEGGETTA777
Veilchen
vekiano
velatsonmez
Velosareon
vencxjo
Vened
Venki
ventana
venticello
ver
verbum
verdakoro
verdantyuu
Verdastelo
verdastelo9604
verdulo
vermouthmjl
Verna0072001
VERODENIA
verogc
Versuss
vertigo93
verymuchso
Vesihiisi
vest
vet
Vethya
vetreny
vexvine
vgigregg
VH
Vibius_Marcus
vicbiz
vicch
vicky_arancia
vicsantos
victor831009
victorhugosilvaspbr
victoriousdigi
victorq10
victorromero85
Vieroe
viet8387
viethungckdl
vijar82
vijaysharma
VikingDude123456
Viko
vikvaering
VilhelmsPort
viljami
vilnat
vin_japan
vincelens
Vincinho
vinhan
Viniuau
vinkaks
vinkara
vintokrutov
Vintotal
vinuplkd
violetanka
ViolettaKoriagina
Violin
violinmike
viorayli
viorel
vipiai
virgil
Virgilia
VirtuOZ
Vishaa
vishalgade18
visualtoday
Vit
vit_baisa
Vitalij
vitoreiji
vitorii
viule
vivace160
Vivian
viviand41
vjohn
vlad
Vladik
Vladimir
vlllhrms
Vo
vo_gne
vocaloidlover39
vodka
VoiceLessQ
Voider
voksa
volkan
voloferenc
voodoo
VornVolken
Vortarulo
vowelharmony
voxbubnya
vpbroman
VPZ
Vraja108
vstrishnik
vudypai
Vulgaris
Vutabani
vvv123
vxern
Vy
Vykan
vyqsaeqq
wabisabi
wacked215
wackjonny
Wadeut
Wadimiy
waeltken
wafa
Wagner1994
WahahaDrills
Wakano
wakaran
wakatyann630
wakawakafoobar
Waldelfe
Waldemar
waldrumpus
Walentinio
walkingwithpigs
wallebot
Walled2023
wallu
walmas
walter_scarborough
waltheof_Northumbria
wanchen
wanderingkate
wangchou
WangDusheng
wanglily22
wangzi0921
wannaC
warikdigital
warmaksen
WarmFoothills
Warnerbroder
warrenbisch
WarsawWill
wasabi
Waseemonline
washisnein
wasshoi
Wassim
Wassmuth
Wassnen
waste
wat
watertreatment
watsonjamisont
watta
wavylips
Wayramaru
wbech
WBojangles
wbrunhayne
wea0
weal5300
Weasel
Webb
Webmaster
webmistusik
websoap
WECANMAKE
Wedarf
Wedd
wedget
weehawken
weihaiping
weipipi
weirdie
WeissL
wellmaxpower
wells
WelshTom1988
Welton
Wemix
wENNVaT
wentzbabble
weregoingunion
werli
wescraftedguy
wesley
wess
WestofEden
wetfart
wetterfree
wettypup
weylaway
weyung
Wezel
wfyanmnm
Whariel
Whidou
whinsp92
whipback
Whiskkebarr
whitefishglobal
whitekite
WhiteKnight
Whitney
why
whykels
Wierdmin
Wilalagapanadolbonow
Wilcynic
Will
will66
willhite2
WilliamKwok
williantoshio
willie7296
WillPlatt
willthemiller
WilsonWong
windra
wingsofintegrity
Winter
Winterfall_0
winterstream
Wiode
wir2ozz
wireman
witbrock
witchrin
WithAWhyNot
WitheredGryphon
Wittich
wittleghoul
Wittydev
WizardGed
Wizek
WM3DAS
wma
wnieboer
Wnisa_sissa
Wobbelle
woldemariam
woldemort12
Wolf
Wolfex1
wolfgangth
wolfwind
Wolgoon
wondersz1
wonkk
woodmouth
wool
Woozlez
wordmagic
woshiheyao
WP7032
wrapman
wreka
wrench
wtfslash
Wu
wubbol
wugongli798
wuhrytz
wuiwie
wumuou
Wuzzy
wwkudu
wxcraft
wyodoodoyw
wzhd
x_meta
xakure
xallace
xamvolagis
Xanatos
Xandaros
Xandra_
Xanthe
xarxes
xavc3141
Xaviertdl
xbx
xDestroyerVx
xellugis
xelus
xenoborg21
XenoKat
XeroXenith
xfarquaad
xfig
xhlulu
Xianan
xiaobalu
xiaofeng502190
xiaohong
xiaomo
xicotenga
xieming
xinhongww
xinqian94
xinyuan0604
xiongmao
xiuqin
xiuyuan
xjjAstrus
xlenchik
xLilithx
xmoffx
Xonok
xorgy
xrchz
Xsotou
xtofu80
xuan
xugermany
xujie8410
xuzhao
xvictoria
xx22yy
XY
xylc
xylian
xylopoppo
xyz_13
XZJqz
yabancee
yacine_1
Yacinegutta
yacsama
yaela107
yagli18
Yagurten
yakakadir
yakk
Yakuwari
Yamabushi
Yamamoto_Noboru
yamanq
yamashin
yamatt3
Yan
Yana_B
Yana_Umk
Yanahma
yanders
yangmaster
yangra
yangsx
yangyusun97
Yanka
YanLi
yanxj1983
yapefan
yaren_Toraman10
yarnx
Yaro
yaron
yarrow
Yashanti
yashar
yashtib1995
YasinLa
YasmineMK
Yassan
yassh
yasukuwa
yatomoya
yatyayat
yavuz
yavuzb
yavuzt
yayaxz
yayoi
Yazanb3
Yazid
ydcok
ye3t
yecca
Yennifer
Yepthatscool
YeshuaC
yesjustryan
yessoos
yetes
yethay
Yeti
Yetiowin
Yettutlay
Yevgeni
yeyue
yfou
yhlyhl
yibu
yici
yifen238
yigitpia
yihags00
yippe
yirhrgyd
Yl
Ylberi
yldz06
yly123
ymmtyuhei
Ynhockey
YoavR
yobiouane
yodamo
yohurokano
Yoihableak
Yokhor
yokota
yoloxochitl
yomamas
Yoman
yomna1993
yomu
yonaka_mousou
yone22
Yordan_A
yorickvidal
York
Yorwba
yoshi44
Yoshidatsukune
yosia49
yossef
Yottanglhab
Yougailes30
YouHardDrive
youmu
Youmu970
youngprocreate
YoungRobin
yourselfiegotleaked
yss123231
yszczaaelg
YT
ytc
ytlreal
ytmssroutlookcom
ytugen
yu
yue_dongchen
YueBei
yufanlou
Yug
yuiyu
yujiang
yujianing
yujin
YukiOnna
yukuhashiguy
Yulduz
yulesan
Yuma_Choco
YumaSalty
Yumeki_sama
yura
yurayurateikoku
yurtkz
Yurufuwa
yurusu
YURY0608
Yush3
yusuf_1991
yusufartuc
yusufco
yusufhakan12
yusufsarici
yusukekan
Yusup
yuta3921
yuta_syss
yutaka
yuumei
yuuya
yuwash
yuya
yuzazaza
Yuzu_Sa_sushi
YVasev
yvesnev
yw_0611
z000
Zabeus
Zac2333
ZacAttackk
zacbennett
Zach7
zacharyofthesea
zachleigh
Zack
Zaghawa
Zagreides
Zaher
Zahia_Ntmazirt
zahurdias
ZakariaHard
zakisukuk
zakkaya
Zaksocool
zalaim
zaman_rasikh
zaneselvans
Zaphod
zarisi
zaure
zawtunlatt
Zay_H_A
zaynchen
zaytsev126
ZDrakido
Zdzich
zebra
ZegPhig
ZehraQorxmaz
zellator
Zenda
Zenov
Zero
ZeroAurora
ZeroChrome
ZeroG
ZETHorse
Zetsuji
zeyde
ZeynepDuruCevirgen
zezhyrule
zgarbas
zgv
Zhanas
zhangsan
zhangtai
zhangxr91
zhangzhang
Zhanmusi
zhaoxin
zhekka
zhou24
zhoucantd
zhoudoufu
zhouj1955
Zifre
ziggsmith
Ziggurat
zineb
zipangu
ZiriSut
ziska
zlisia
zmah47jr
zmg213
zmoo
znc
Zoe
zoeker
ZoeUK
zogwarg
zoom
Zorak
zorgzikhnit
zormax
zornn
zosia
zottip
zpaden
ZPVIP
zrajm
zSCRAM
zsrtrgh
Zucker_t
zuikng
zumbeispiel
zumley
zurajama
Zuriberri
Zurich899
zustiger
zvaigzne
zvzuibqx
zweideutige
zweisamkeit
zwhzwh
Zxcv
zy605334918
zyfwong
Zylx
zyy915
Zzeynep
zzxjoanw
zzz
zzztat
````


### SudachiDict 上游声明（UniDic、NEologd）

````text
LEGAL NOTICE INFORMATION
========================

- All the files in this distribution are covered under the Apache License
version 2.0. (see the file LICENSE-2.0.txt)


- src/main/text/small_lex.csv contains a part
  of UniDic (https://unidic.ninjal.ac.jp/).
- src/main/text/matrix.def.zip is a part of UniDic.

Copyright (c) 2011-2013, The UniDic Consortium
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

 * Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.

 * Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the
   distribution.

 * Neither the name of the UniDic Consortium nor the names of its
   contributors may be used to endorse or promote products derived
   from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.


- src/main/text/core_lex.csv and src/main/text/notcore_lex.csv contain
a part of NEologd (https://github.com/neologd/mecab-unidic-neologd).

Copyright (C) 2015-2019 Toshinori Sato (@overlast)

      https://github.com/neologd/mecab-unidic-neologd

    i. 本データは、株式会社はてなが提供するはてなキーワード一覧ファイル
       中の表記、及び、読み仮名の大半を使用している。

       はてなキーワード一覧ファイルの著作権は、株式会社はてなにある。

       はてなキーワード一覧ファイルの使用条件に基づき、また、
       データ使用の許可を頂いたことに対する感謝の意を込めて、
       以下に株式会社はてなおよびはてなキーワードへの参照をURLで示す。

       株式会社はてな : http://hatenacorp.jp/information/outline

       はてなキーワード :
       http://developer.hatena.ne.jp/ja/documents/keyword/misc/catalog

   ii. 本データは、日本郵便株式会社が提供する郵便番号データ中の表記、
       及び、読み仮名を使用している。

       日本郵便株式会社は、郵便番号データに限っては著作権を主張しないと
       述べている。

       日本郵便株式会社の郵便番号データに対する感謝の意を込めて、
       以下に日本郵便株式会社および郵便番号データへの参照をURLで示す。

       日本郵便株式会社 :
         http://www.post.japanpost.jp/about/profile.html

       郵便番号データ :
         http://www.post.japanpost.jp/zipcode/dl/readme.html

  iii. 本データは、スナフキん氏が提供する日本全国駅名一覧中の表記、及び
       読み仮名を使用している。

       日本全国駅名一覧の著作権は、スナフキん氏にある。

       スナフキん氏は 「このデータを利用されるのは自由ですが、その際に
       不利益を被ったりした場合でも、スナフキんは一切責任は負えません
       ことをご承知おき下さい」と述べている。

       スナフキん氏に対する感謝の意を込めて、
       以下に日本全国駅名一覧のコーナーへの参照をURLで示す。

       日本全国駅名一覧のコーナー :
         http://www5a.biglobe.ne.jp/~harako/data/station.htm

   iv. 本データは、工藤拓氏が提供する人名(姓/名)エントリデータ中の、
       漢字表記の姓・名とそれに対応する読み仮名を使用している。

       人名(姓/名)エントリデータは被災者・安否不明者の人名の
       表記揺れ対策として、Mozcの人名辞書を活用できるという
       工藤氏の考えによって提供されている。

       工藤氏に対する感謝の意を込めて、
       以下にデータ本体と経緯が分かる情報への参照をURLで示す。

       人名(姓/名)エントリデータ :
         http://chasen.org/~taku/software/misc/personal_name.zip

       上記データが提供されることになった経緯
         http://togetter.com/li/111529

    v. 本データは、Web上からクロールした大量の文書データから抽出した
       表記とそれに対応する読み仮名のデータを含んでいる。

       抽出した表記とそれに対応する読み仮名の組は、上記の i. から iv.
       の言語資源の組み合わせによって得られる組のみを採録した。

       Web 上に文書データを公開して下さっている皆様に感謝いたします。

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
````


### 词典适用的许可正文

#### Apache-2.0

[发布方正文](https://www.apache.org/licenses/LICENSE-2.0.txt)

````text
Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
````


#### CC-BY-2.0-FR

[发布方正文](https://creativecommons.org/licenses/by/2.0/fr/legalcode)

````text
Paternité - 2.0

Creative Commons n'est pas un cabinet d'avocats et ne fournit pas de services
de conseil juridique. La distribution de la présente version de ce contrat ne
crée aucune relation juridique entre les parties au contrat présenté ci-après
et Creative Commons. Creative Commons fournit cette offre de contrat-type en
l'état, à seule fin d'information. Creative Commons ne saurait être tenu
responsable des éventuels préjudices résultant du contenu ou de l'utilisation
de ce contrat.

Contrat

L'Oeuvre (telle que définie ci-dessous) est mise à disposition selon les termes
du présent contrat appelé Contrat Public Creative Commons (dénommé ici « CPCC »
ou « Contrat »). L'Oeuvre est protégée par le droit de la propriété littéraire
et artistique (droit d'auteur, droits voisins, droits des producteurs de bases
de données) ou toute autre loi applicable. Toute utilisation de l'Oeuvre
autrement qu'explicitement autorisée selon ce Contrat ou le droit applicable
est interdite.

L'exercice sur l'Oeuvre de tout droit proposé par le présent contrat vaut
acceptation de celui-ci. Selon les termes et les obligations du présent
contrat, la partie Offrante propose à la partie Acceptante l'exercice de
certains droits présentés ci-après, et l'Acceptant en approuve les termes et
conditions d'utilisation.

1. Définitions

a. « Oeuvre » : oeuvre de l'esprit protégeable par le droit de la propriété
littéraire et artistique ou toute loi applicable et qui est mise à disposition
selon les termes du présent Contrat.

b. « Oeuvre dite Collective » : une oeuvre dans laquelle l'oeuvre, dans sa
forme intégrale et non modifiée, est assemblée en un ensemble collectif avec
d'autres contributions qui constituent en elles-mêmes des oeuvres séparées et
indépendantes. Constituent notamment des Oeuvres dites Collectives les
publications périodiques, les anthologies ou les encyclopédies. Aux termes de
la présente autorisation, une oeuvre qui constitue une Oeuvre dite Collective
ne sera pas considérée comme une Oeuvre dite Dérivée (telle que définie ci-
après).

c. « Oeuvre dite Dérivée » : une oeuvre créée soit à partir de l'Oeuvre seule,
soit à partir de l'Oeuvre et d'autres oeuvres préexistantes. Constituent
notamment des Oeuvres dites Dérivées les traductions, les arrangements
musicaux, les adaptations théâtrales, littéraires ou cinématographiques, les
enregistrements sonores, les reproductions par un art ou un procédé quelconque,
les résumés, ou toute autre forme sous laquelle l'Oeuvre puisse être remaniée,
modifiée, transformée ou adaptée, à l'exception d'une oeuvre qui constitue une
Oeuvre dite Collective. Une Oeuvre dite Collective ne sera pas considérée comme
une Oeuvre dite Dérivée aux termes du présent Contrat. Dans le cas où l'Oeuvre
serait une composition musicale ou un enregistrement sonore, la synchronisation
de l'oeuvre avec une image animée sera considérée comme une Oeuvre dite Dérivée
pour les propos de ce Contrat.

d. « Auteur original » : la ou les personnes physiques qui ont créé l'Oeuvre.

e. « Offrant » : la ou les personne(s) physique(s) ou morale(s) qui proposent
la mise à disposition de l'Oeuvre selon les termes du présent Contrat.

f. « Acceptant » : la personne physique ou morale qui accepte le présent
contrat et exerce des droits sans en avoir violé les termes au préalable ou qui
a reçu l'autorisation expresse de l'Offrant d'exercer des droits dans le cadre
du présent contrat malgré une précédente violation de ce contrat.

2. Exceptions aux droits exclusifs. Aucune disposition de ce contrat n'a pour
intention de réduire, limiter ou restreindre les prérogatives issues des
exceptions aux droits, de l'épuisement des droits ou d'autres limitations aux
droits exclusifs des ayants droit selon le droit de la propriété littéraire et
artistique ou les autres lois applicables.

3. Autorisation. Soumis aux termes et conditions définis dans cette
autorisation, et ceci pendant toute la durée de protection de l'Oeuvre par le
droit de la propriété littéraire et artistique ou le droit applicable,
l'Offrant accorde à l'Acceptant l'autorisation mondiale d'exercer à titre
gratuit et non exclusif les droits suivants :

a. reproduire l'Oeuvre, incorporer l'Oeuvre dans une ou plusieurs Oeuvres dites
Collectives et reproduire l'Oeuvre telle qu'incorporée dans lesdites Oeuvres
dites Collectives;

b. créer et reproduire des Oeuvres dites Dérivées;

c. distribuer des exemplaires ou enregistrements, présenter, représenter ou
communiquer l'Oeuvre au public par tout procédé technique, y compris incorporée
dans des Oeuvres Collectives;

d. distribuer des exemplaires ou phonogrammes, présenter, représenter ou
communiquer au public des Oeuvres dites Dérivées par tout procédé technique;

e. lorsque l'Oeuvre est une base de données, extraire et réutiliser des parties
substantielles de l'Oeuvre.

Les droits mentionnés ci-dessus peuvent être exercés sur tous les supports,
médias, procédés techniques et formats. Les droits ci-dessus incluent le droit
d'effectuer les modifications nécessaires techniquement à l'exercice des droits
dans d'autres formats et procédés techniques. L'exercice de tous les droits qui
ne sont pas expressément autorisés par l'Offrant ou dont il n'aurait pas la
gestion demeure réservé, notamment les mécanismes de gestion collective
obligatoire applicables décrits à l'article 4(c).

4. Restrictions. L'autorisation accordée par l'article 3 est expressément
assujettie et limitée par le respect des restrictions suivantes :

a. L'Acceptant peut reproduire, distribuer, représenter ou communiquer au
public l'Oeuvre y compris par voie numérique uniquement selon les termes de ce
Contrat. L'Acceptant doit inclure une copie ou l'adresse Internet (Identifiant
Uniforme de Ressource) du présent Contrat à toute reproduction ou
enregistrement de l'Oeuvre que l'Acceptant distribue, représente ou communique
au public y compris par voie numérique. L'Acceptant ne peut pas offrir ou
imposer de conditions d'utilisation de l'Oeuvre qui altèrent ou restreignent
les termes du présent Contrat ou l'exercice des droits qui y sont accordés au
bénéficiaire. L'Acceptant ne peut pas céder de droits sur l'Oeuvre. L'Acceptant
doit conserver intactes toutes les informations qui renvoient à ce Contrat et à
l'exonération de responsabilité. L'Acceptant ne peut pas reproduire,
distribuer, représenter ou communiquer au public l'Oeuvre, y compris par voie
numérique, en utilisant une mesure technique de contrôle d'accès ou de contrôle
d'utilisation qui serait contradictoire avec les termes de cet Accord
contractuel. Les mentions ci-dessus s'appliquent à l'Oeuvre telle qu'incorporée
dans une Oeuvre dite Collective, mais, en dehors de l'Oeuvre en elle-même, ne
soumettent pas l'Oeuvre dite Collective, aux termes du présent Contrat. Si
l'Acceptant crée une Oeuvre dite Collective, à la demande de tout Offrant, il
devra, dans la mesure du possible, retirer de l'Oeuvre dite Collective toute
référence au dit Offrant, comme demandé. Si l'Acceptant crée une Oeuvre dite
Collective, à la demande de tout Auteur, il devra, dans la mesure du possible,
retirer de l'Oeuvre dite Collective toute référence au dit Auteur, comme
demandé. Si l'Acceptant crée une Oeuvre dite Dérivée, à la demande de tout
Offrant, il devra, dans la mesure du possible, retirer de l'Oeuvre dite Dérivée
toute référence au dit Offrant, comme demandé. Si l'Acceptant crée une Oeuvre
dite Dérivée, à la demande de tout Auteur, il devra, dans la mesure du
possible, retirer de l'Oeuvre dite Dérivée toute référence au dit Auteur, comme
demandé.

b. Si l'Acceptant reproduit, distribue, représente ou communique au public, y
compris par voie numérique, l'Oeuvre ou toute Oeuvre dite Dérivée ou toute
Oeuvre dite Collective, il doit conserver intactes toutes les informations sur
le régime des droits et en attribuer la paternité à l'Auteur Original, de
manière raisonnable au regard au médium ou au moyen utilisé. Il doit
communiquer le nom de l'Auteur Original ou son éventuel pseudonyme s'il est
indiqué ; le titre de l'Oeuvre Originale s'il est indiqué ; dans la mesure du
possible, l'adresse Internet ou Identifiant Uniforme de Ressource (URI), s'il
existe, spécifié par l'Offrant comme associé à l'Oeuvre, à moins que cette
adresse ne renvoie pas aux informations légales (paternité et conditions
d'utilisation de l'Oeuvre). Dans le cas d'une Oeuvre dite Dérivée, il doit
indiquer les éléments identifiant l'utilisation l'Oeuvre dans l'Oeuvre dite
Dérivée par exemple « Traduction anglaise de l'Oeuvre par l'Auteur Original »
ou « Scénario basé sur l'Oeuvre par l'Auteur Original ». Ces obligations
d'attribution de paternité doivent être exécutées de manière raisonnable.
Cependant, dans le cas d'une Oeuvre dite Dérivée ou d'une Oeuvre dite
Collective, ces informations doivent, au minimum, apparaître à la place et de
manière aussi visible que celles à laquelle apparaissent les informations de
même nature.

c. Dans le cas où une utilisation de l'Oeuvre serait soumise à un régime légal
de gestion collective obligatoire, l'Offrant se réserve le droit exclusif de
collecter ces redevances par l'intermédiaire de la société de perception et de
répartition des droits compétente. Sont notamment concernés la radiodiffusion
et la communication dans un lieu public de phonogrammes publiés à des fins de
commerce, certains cas de retransmission par câble et satellite, la copie
privée d'Oeuvres fixées sur phonogrammes ou vidéogrammes, la reproduction par
reprographie.

5. Garantie et exonération de responsabilité

a. En mettant l'Oeuvre à la disposition du public selon les termes de ce
Contrat, l'Offrant déclare de bonne foi qu'à sa connaissance et dans les
limites d'une enquête raisonnable :

- L'Offrant a obtenu tous les droits sur l'Oeuvre nécessaires pour pouvoir
autoriser l'exercice des droits accordés par le présent Contrat, et permettre
la jouissance paisible et l'exercice licite de ces droits, ceci sans que
l'Acceptant n'ait aucune obligation de verser de rémunération ou tout autre
paiement ou droits, dans la limite des mécanismes de gestion collective
obligatoire applicables décrits à l'article 4(e);

- L'Oeuvre n'est constitutive ni d'une violation des droits de tiers, notamment
du droit de la propriété littéraire et artistique, du droit des marques, du
droit de l'information, du droit civil ou de tout autre droit, ni de
diffamation, de violation de la vie privée ou de tout autre préjudice délictuel
à l'égard de toute tierce partie.

b. A l'exception des situations expressément mentionnées dans le présent
Contrat ou dans un autre accord écrit, ou exigées par la loi applicable,
l'Oeuvre est mise à disposition en l'état sans garantie d'aucune sorte, qu'elle
soit expresse ou tacite, y compris à l'égard du contenu ou de l'exactitude de
l'Oeuvre.

6. Limitation de responsabilité. A l'exception des garanties d'ordre public
imposées par la loi applicable et des réparations imposées par le régime de la
responsabilité vis-à-vis d'un tiers en raison de la violation des garanties
prévues par l'article 5 du présent contrat, l'Offrant ne sera en aucun cas tenu
responsable vis-à-vis de l'Acceptant, sur la base d'aucune théorie légale ni en
raison d'aucun préjudice direct, indirect, matériel ou moral, résultant de
l'exécution du présent Contrat ou de l'utilisation de l'Oeuvre, y compris dans
l'hypothèse où l'Offrant avait connaissance de la possible existence d'un tel
préjudice.

7. Résiliation

a. Tout manquement aux termes du contrat par l'Acceptant entraîne la
résiliation automatique du Contrat et la fin des droits qui en découlent.
Cependant, le contrat conserve ses effets envers les personnes physiques ou
morales qui ont reçu de la part de l'Acceptant, en exécution du présent
contrat, la mise à disposition d'Oeuvres dites Dérivées, ou d'Oeuvres dites
Collectives, ceci tant qu'elles respectent pleinement leurs obligations. Les
sections 1, 2, 5, 6 et 7 du contrat continuent à s'appliquer après la
résiliation de celui-ci.

b. Dans les limites indiquées ci-dessus, le présent Contrat s'applique pendant
toute la durée de protection de l'Oeuvre selon le droit applicable. Néanmoins,
l'Offrant se réserve à tout moment le droit d'exploiter l'Oeuvre sous des
conditions contractuelles différentes, ou d'en cesser la diffusion; cependant,
le recours à cette option ne doit pas conduire à retirer les effets du présent
Contrat (ou de tout contrat qui a été ou doit être accordé selon les termes de
ce Contrat), et ce Contrat continuera à s'appliquer dans tous ses effets
jusqu'à ce que sa résiliation intervienne dans les conditions décrites ci-
dessus.

8. Divers

a. A chaque reproduction ou communication au public par voie numérique de
l'Oeuvre ou d'une Oeuvre dite Collective par l'Acceptant, l'Offrant propose au
bénéficiaire une offre de mise à disposition de l'Oeuvre dans des termes et
conditions identiques à ceux accordés à la partie Acceptante dans le présent
Contrat.

b. A chaque reproduction ou communication au public par voie numérique d'une
Oeuvre dite Dérivée par l'Acceptant, l'Offrant propose au bénéficiaire une
offre de mise à disposition du bénéficiaire de l'Oeuvre originale dans des
termes et conditions identiques à ceux accordés à la partie Acceptante dans le
présent Contrat.

c. La nullité ou l'inapplicabilité d'une quelconque disposition de ce Contrat
au regard de la loi applicable n'affecte pas celle des autres dispositions qui
resteront pleinement valides et applicables. Sans action additionnelle par les
parties à cet accord, lesdites dispositions devront être interprétées dans la
mesure minimum nécessaire à leur validité et leur applicabilité.

d. Aucune limite, renonciation ou modification des termes ou dispositions du
présent Contrat ne pourra être acceptée sans le consentement écrit et signé de
la partie compétente.

e. Ce Contrat constitue le seul accord entre les parties à propos de l'Oeuvre
mise ici à disposition. Il n'existe aucun élément annexe, accord supplémentaire
ou mandat portant sur cette Oeuvre en dehors des éléments mentionnés ici.
L'Offrant ne sera tenu par aucune disposition supplémentaire qui pourrait
apparaître dans une quelconque communication en provenance de l'Acceptant. Ce
Contrat ne peut être modifié sans l'accord mutuel écrit de l'Offrant et de
l'Acceptant.

f. Le droit applicable est le droit français.

Creative Commons n'est pas partie à ce Contrat et n'offre aucune forme de
garantie relative à l'Oeuvre. Creative Commons décline toute responsabilité à
l'égard de l'Acceptant ou de toute autre partie, quel que soit le fondement
légal de cette responsabilité et quel que soit le préjudice subi, direct,
indirect, matériel ou moral, qui surviendrait en rapport avec le présent
Contrat. Cependant, si Creative Commons s'est expressément identifié comme
Offrant pour mettre une Oeuvre à disposition selon les termes de ce Contrat,
Creative Commons jouira de tous les droits et obligations d'un Offrant.

A l'exception des fins limitées à informer le public que l'Oeuvre est mise à
disposition sous CPCC, aucune des parties n'utilisera la marque « Creative
Commons » ou toute autre indication ou logo afférent sans le consentement
préalable écrit de Creative Commons. Toute utilisation autorisée devra être
effectuée en conformité avec les lignes directrices de Creative Commons à jour
au moment de l'utilisation, telles qu'elles sont disponibles sur son site
Internet ou sur simple demande.

Creative Commons peut être contacté à https://creativecommons.org/ .
````


#### CC-BY-3.0

[发布方正文](https://creativecommons.org/licenses/by/3.0/legalcode)

````text
Creative Commons Legal Code

Attribution 3.0 Unported

    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE
    LEGAL SERVICES. DISTRIBUTION OF THIS LICENSE DOES NOT CREATE AN
    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS
    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES
    REGARDING THE INFORMATION PROVIDED, AND DISCLAIMS LIABILITY FOR
    DAMAGES RESULTING FROM ITS USE.

License

THE WORK (AS DEFINED BELOW) IS PROVIDED UNDER THE TERMS OF THIS CREATIVE
COMMONS PUBLIC LICENSE ("CCPL" OR "LICENSE"). THE WORK IS PROTECTED BY
COPYRIGHT AND/OR OTHER APPLICABLE LAW. ANY USE OF THE WORK OTHER THAN AS
AUTHORIZED UNDER THIS LICENSE OR COPYRIGHT LAW IS PROHIBITED.

BY EXERCISING ANY RIGHTS TO THE WORK PROVIDED HERE, YOU ACCEPT AND AGREE
TO BE BOUND BY THE TERMS OF THIS LICENSE. TO THE EXTENT THIS LICENSE MAY
BE CONSIDERED TO BE A CONTRACT, THE LICENSOR GRANTS YOU THE RIGHTS
CONTAINED HERE IN CONSIDERATION OF YOUR ACCEPTANCE OF SUCH TERMS AND
CONDITIONS.

1. Definitions

 a. "Adaptation" means a work based upon the Work, or upon the Work and
    other pre-existing works, such as a translation, adaptation,
    derivative work, arrangement of music or other alterations of a
    literary or artistic work, or phonogram or performance and includes
    cinematographic adaptations or any other form in which the Work may be
    recast, transformed, or adapted including in any form recognizably
    derived from the original, except that a work that constitutes a
    Collection will not be considered an Adaptation for the purpose of
    this License. For the avoidance of doubt, where the Work is a musical
    work, performance or phonogram, the synchronization of the Work in
    timed-relation with a moving image ("synching") will be considered an
    Adaptation for the purpose of this License.
 b. "Collection" means a collection of literary or artistic works, such as
    encyclopedias and anthologies, or performances, phonograms or
    broadcasts, or other works or subject matter other than works listed
    in Section 1(f) below, which, by reason of the selection and
    arrangement of their contents, constitute intellectual creations, in
    which the Work is included in its entirety in unmodified form along
    with one or more other contributions, each constituting separate and
    independent works in themselves, which together are assembled into a
    collective whole. A work that constitutes a Collection will not be
    considered an Adaptation (as defined above) for the purposes of this
    License.
 c. "Distribute" means to make available to the public the original and
    copies of the Work or Adaptation, as appropriate, through sale or
    other transfer of ownership.
 d. "Licensor" means the individual, individuals, entity or entities that
    offer(s) the Work under the terms of this License.
 e. "Original Author" means, in the case of a literary or artistic work,
    the individual, individuals, entity or entities who created the Work
    or if no individual or entity can be identified, the publisher; and in
    addition (i) in the case of a performance the actors, singers,
    musicians, dancers, and other persons who act, sing, deliver, declaim,
    play in, interpret or otherwise perform literary or artistic works or
    expressions of folklore; (ii) in the case of a phonogram the producer
    being the person or legal entity who first fixes the sounds of a
    performance or other sounds; and, (iii) in the case of broadcasts, the
    organization that transmits the broadcast.
 f. "Work" means the literary and/or artistic work offered under the terms
    of this License including without limitation any production in the
    literary, scientific and artistic domain, whatever may be the mode or
    form of its expression including digital form, such as a book,
    pamphlet and other writing; a lecture, address, sermon or other work
    of the same nature; a dramatic or dramatico-musical work; a
    choreographic work or entertainment in dumb show; a musical
    composition with or without words; a cinematographic work to which are
    assimilated works expressed by a process analogous to cinematography;
    a work of drawing, painting, architecture, sculpture, engraving or
    lithography; a photographic work to which are assimilated works
    expressed by a process analogous to photography; a work of applied
    art; an illustration, map, plan, sketch or three-dimensional work
    relative to geography, topography, architecture or science; a
    performance; a broadcast; a phonogram; a compilation of data to the
    extent it is protected as a copyrightable work; or a work performed by
    a variety or circus performer to the extent it is not otherwise
    considered a literary or artistic work.
 g. "You" means an individual or entity exercising rights under this
    License who has not previously violated the terms of this License with
    respect to the Work, or who has received express permission from the
    Licensor to exercise rights under this License despite a previous
    violation.
 h. "Publicly Perform" means to perform public recitations of the Work and
    to communicate to the public those public recitations, by any means or
    process, including by wire or wireless means or public digital
    performances; to make available to the public Works in such a way that
    members of the public may access these Works from a place and at a
    place individually chosen by them; to perform the Work to the public
    by any means or process and the communication to the public of the
    performances of the Work, including by public digital performance; to
    broadcast and rebroadcast the Work by any means including signs,
    sounds or images.
 i. "Reproduce" means to make copies of the Work by any means including
    without limitation by sound or visual recordings and the right of
    fixation and reproducing fixations of the Work, including storage of a
    protected performance or phonogram in digital form or other electronic
    medium.

2. Fair Dealing Rights. Nothing in this License is intended to reduce,
limit, or restrict any uses free from copyright or rights arising from
limitations or exceptions that are provided for in connection with the
copyright protection under copyright law or other applicable laws.

3. License Grant. Subject to the terms and conditions of this License,
Licensor hereby grants You a worldwide, royalty-free, non-exclusive,
perpetual (for the duration of the applicable copyright) license to
exercise the rights in the Work as stated below:

 a. to Reproduce the Work, to incorporate the Work into one or more
    Collections, and to Reproduce the Work as incorporated in the
    Collections;
 b. to create and Reproduce Adaptations provided that any such Adaptation,
    including any translation in any medium, takes reasonable steps to
    clearly label, demarcate or otherwise identify that changes were made
    to the original Work. For example, a translation could be marked "The
    original work was translated from English to Spanish," or a
    modification could indicate "The original work has been modified.";
 c. to Distribute and Publicly Perform the Work including as incorporated
    in Collections; and,
 d. to Distribute and Publicly Perform Adaptations.
 e. For the avoidance of doubt:

     i. Non-waivable Compulsory License Schemes. In those jurisdictions in
        which the right to collect royalties through any statutory or
        compulsory licensing scheme cannot be waived, the Licensor
        reserves the exclusive right to collect such royalties for any
        exercise by You of the rights granted under this License;
    ii. Waivable Compulsory License Schemes. In those jurisdictions in
        which the right to collect royalties through any statutory or
        compulsory licensing scheme can be waived, the Licensor waives the
        exclusive right to collect such royalties for any exercise by You
        of the rights granted under this License; and,
   iii. Voluntary License Schemes. The Licensor waives the right to
        collect royalties, whether individually or, in the event that the
        Licensor is a member of a collecting society that administers
        voluntary licensing schemes, via that society, from any exercise
        by You of the rights granted under this License.

The above rights may be exercised in all media and formats whether now
known or hereafter devised. The above rights include the right to make
such modifications as are technically necessary to exercise the rights in
other media and formats. Subject to Section 8(f), all rights not expressly
granted by Licensor are hereby reserved.

4. Restrictions. The license granted in Section 3 above is expressly made
subject to and limited by the following restrictions:

 a. You may Distribute or Publicly Perform the Work only under the terms
    of this License. You must include a copy of, or the Uniform Resource
    Identifier (URI) for, this License with every copy of the Work You
    Distribute or Publicly Perform. You may not offer or impose any terms
    on the Work that restrict the terms of this License or the ability of
    the recipient of the Work to exercise the rights granted to that
    recipient under the terms of the License. You may not sublicense the
    Work. You must keep intact all notices that refer to this License and
    to the disclaimer of warranties with every copy of the Work You
    Distribute or Publicly Perform. When You Distribute or Publicly
    Perform the Work, You may not impose any effective technological
    measures on the Work that restrict the ability of a recipient of the
    Work from You to exercise the rights granted to that recipient under
    the terms of the License. This Section 4(a) applies to the Work as
    incorporated in a Collection, but this does not require the Collection
    apart from the Work itself to be made subject to the terms of this
    License. If You create a Collection, upon notice from any Licensor You
    must, to the extent practicable, remove from the Collection any credit
    as required by Section 4(b), as requested. If You create an
    Adaptation, upon notice from any Licensor You must, to the extent
    practicable, remove from the Adaptation any credit as required by
    Section 4(b), as requested.
 b. If You Distribute, or Publicly Perform the Work or any Adaptations or
    Collections, You must, unless a request has been made pursuant to
    Section 4(a), keep intact all copyright notices for the Work and
    provide, reasonable to the medium or means You are utilizing: (i) the
    name of the Original Author (or pseudonym, if applicable) if supplied,
    and/or if the Original Author and/or Licensor designate another party
    or parties (e.g., a sponsor institute, publishing entity, journal) for
    attribution ("Attribution Parties") in Licensor's copyright notice,
    terms of service or by other reasonable means, the name of such party
    or parties; (ii) the title of the Work if supplied; (iii) to the
    extent reasonably practicable, the URI, if any, that Licensor
    specifies to be associated with the Work, unless such URI does not
    refer to the copyright notice or licensing information for the Work;
    and (iv) , consistent with Section 3(b), in the case of an Adaptation,
    a credit identifying the use of the Work in the Adaptation (e.g.,
    "French translation of the Work by Original Author," or "Screenplay
    based on original Work by Original Author"). The credit required by
    this Section 4 (b) may be implemented in any reasonable manner;
    provided, however, that in the case of a Adaptation or Collection, at
    a minimum such credit will appear, if a credit for all contributing
    authors of the Adaptation or Collection appears, then as part of these
    credits and in a manner at least as prominent as the credits for the
    other contributing authors. For the avoidance of doubt, You may only
    use the credit required by this Section for the purpose of attribution
    in the manner set out above and, by exercising Your rights under this
    License, You may not implicitly or explicitly assert or imply any
    connection with, sponsorship or endorsement by the Original Author,
    Licensor and/or Attribution Parties, as appropriate, of You or Your
    use of the Work, without the separate, express prior written
    permission of the Original Author, Licensor and/or Attribution
    Parties.
 c. Except as otherwise agreed in writing by the Licensor or as may be
    otherwise permitted by applicable law, if You Reproduce, Distribute or
    Publicly Perform the Work either by itself or as part of any
    Adaptations or Collections, You must not distort, mutilate, modify or
    take other derogatory action in relation to the Work which would be
    prejudicial to the Original Author's honor or reputation. Licensor
    agrees that in those jurisdictions (e.g. Japan), in which any exercise
    of the right granted in Section 3(b) of this License (the right to
    make Adaptations) would be deemed to be a distortion, mutilation,
    modification or other derogatory action prejudicial to the Original
    Author's honor and reputation, the Licensor will waive or not assert,
    as appropriate, this Section, to the fullest extent permitted by the
    applicable national law, to enable You to reasonably exercise Your
    right under Section 3(b) of this License (right to make Adaptations)
    but not otherwise.

5. Representations, Warranties and Disclaimer

UNLESS OTHERWISE MUTUALLY AGREED TO BY THE PARTIES IN WRITING, LICENSOR
OFFERS THE WORK AS-IS AND MAKES NO REPRESENTATIONS OR WARRANTIES OF ANY
KIND CONCERNING THE WORK, EXPRESS, IMPLIED, STATUTORY OR OTHERWISE,
INCLUDING, WITHOUT LIMITATION, WARRANTIES OF TITLE, MERCHANTIBILITY,
FITNESS FOR A PARTICULAR PURPOSE, NONINFRINGEMENT, OR THE ABSENCE OF
LATENT OR OTHER DEFECTS, ACCURACY, OR THE PRESENCE OF ABSENCE OF ERRORS,
WHETHER OR NOT DISCOVERABLE. SOME JURISDICTIONS DO NOT ALLOW THE EXCLUSION
OF IMPLIED WARRANTIES, SO SUCH EXCLUSION MAY NOT APPLY TO YOU.

6. Limitation on Liability. EXCEPT TO THE EXTENT REQUIRED BY APPLICABLE
LAW, IN NO EVENT WILL LICENSOR BE LIABLE TO YOU ON ANY LEGAL THEORY FOR
ANY SPECIAL, INCIDENTAL, CONSEQUENTIAL, PUNITIVE OR EXEMPLARY DAMAGES
ARISING OUT OF THIS LICENSE OR THE USE OF THE WORK, EVEN IF LICENSOR HAS
BEEN ADVISED OF THE POSSIBILITY OF SUCH DAMAGES.

7. Termination

 a. This License and the rights granted hereunder will terminate
    automatically upon any breach by You of the terms of this License.
    Individuals or entities who have received Adaptations or Collections
    from You under this License, however, will not have their licenses
    terminated provided such individuals or entities remain in full
    compliance with those licenses. Sections 1, 2, 5, 6, 7, and 8 will
    survive any termination of this License.
 b. Subject to the above terms and conditions, the license granted here is
    perpetual (for the duration of the applicable copyright in the Work).
    Notwithstanding the above, Licensor reserves the right to release the
    Work under different license terms or to stop distributing the Work at
    any time; provided, however that any such election will not serve to
    withdraw this License (or any other license that has been, or is
    required to be, granted under the terms of this License), and this
    License will continue in full force and effect unless terminated as
    stated above.

8. Miscellaneous

 a. Each time You Distribute or Publicly Perform the Work or a Collection,
    the Licensor offers to the recipient a license to the Work on the same
    terms and conditions as the license granted to You under this License.
 b. Each time You Distribute or Publicly Perform an Adaptation, Licensor
    offers to the recipient a license to the original Work on the same
    terms and conditions as the license granted to You under this License.
 c. If any provision of this License is invalid or unenforceable under
    applicable law, it shall not affect the validity or enforceability of
    the remainder of the terms of this License, and without further action
    by the parties to this agreement, such provision shall be reformed to
    the minimum extent necessary to make such provision valid and
    enforceable.
 d. No term or provision of this License shall be deemed waived and no
    breach consented to unless such waiver or consent shall be in writing
    and signed by the party to be charged with such waiver or consent.
 e. This License constitutes the entire agreement between the parties with
    respect to the Work licensed here. There are no understandings,
    agreements or representations with respect to the Work not specified
    here. Licensor shall not be bound by any additional provisions that
    may appear in any communication from You. This License may not be
    modified without the mutual written agreement of the Licensor and You.
 f. The rights granted under, and the subject matter referenced, in this
    License were drafted utilizing the terminology of the Berne Convention
    for the Protection of Literary and Artistic Works (as amended on
    September 28, 1979), the Rome Convention of 1961, the WIPO Copyright
    Treaty of 1996, the WIPO Performances and Phonograms Treaty of 1996
    and the Universal Copyright Convention (as revised on July 24, 1971).
    These rights and subject matter take effect in the relevant
    jurisdiction in which the License terms are sought to be enforced
    according to the corresponding provisions of the implementation of
    those treaty provisions in the applicable national law. If the
    standard suite of rights granted under applicable copyright law
    includes additional rights not granted under this License, such
    additional rights are deemed to be included in the License; this
    License is not intended to restrict the license of any rights under
    applicable law.


Creative Commons Notice

    Creative Commons is not a party to this License, and makes no warranty
    whatsoever in connection with the Work. Creative Commons will not be
    liable to You or any party on any legal theory for any damages
    whatsoever, including without limitation any general, special,
    incidental or consequential damages arising in connection to this
    license. Notwithstanding the foregoing two (2) sentences, if Creative
    Commons has expressly identified itself as the Licensor hereunder, it
    shall have all rights and obligations of Licensor.

    Except for the limited purpose of indicating to the public that the
    Work is licensed under the CCPL, Creative Commons does not authorize
    the use by either party of the trademark "Creative Commons" or any
    related trademark or logo of Creative Commons without the prior
    written consent of Creative Commons. Any permitted use will be in
    compliance with Creative Commons' then-current trademark usage
    guidelines, as may be published on its website or otherwise made
    available upon request from time to time. For the avoidance of doubt,
    this trademark restriction does not form part of this License.

    Creative Commons may be contacted at https://creativecommons.org/.
````


#### CC-BY-4.0

[发布方正文](https://creativecommons.org/licenses/by/4.0/legalcode.txt)

````text
Attribution 4.0 International

=======================================================================

Creative Commons Corporation ("Creative Commons") is not a law firm and
does not provide legal services or legal advice. Distribution of
Creative Commons public licenses does not create a lawyer-client or
other relationship. Creative Commons makes its licenses and related
information available on an "as-is" basis. Creative Commons gives no
warranties regarding its licenses, any material licensed under their
terms and conditions, or any related information. Creative Commons
disclaims all liability for damages resulting from their use to the
fullest extent possible.

Using Creative Commons Public Licenses

Creative Commons public licenses provide a standard set of terms and
conditions that creators and other rights holders may use to share
original works of authorship and other material subject to copyright
and certain other rights specified in the public license below. The
following considerations are for informational purposes only, are not
exhaustive, and do not form part of our licenses.

     Considerations for licensors: Our public licenses are
     intended for use by those authorized to give the public
     permission to use material in ways otherwise restricted by
     copyright and certain other rights. Our licenses are
     irrevocable. Licensors should read and understand the terms
     and conditions of the license they choose before applying it.
     Licensors should also secure all rights necessary before
     applying our licenses so that the public can reuse the
     material as expected. Licensors should clearly mark any
     material not subject to the license. This includes other CC-
     licensed material, or material used under an exception or
     limitation to copyright. More considerations for licensors:
    wiki.creativecommons.org/Considerations_for_licensors

     Considerations for the public: By using one of our public
     licenses, a licensor grants the public permission to use the
     licensed material under specified terms and conditions. If
     the licensor's permission is not necessary for any reason--for
     example, because of any applicable exception or limitation to
     copyright--then that use is not regulated by the license. Our
     licenses grant only permissions under copyright and certain
     other rights that a licensor has authority to grant. Use of
     the licensed material may still be restricted for other
     reasons, including because others have copyright or other
     rights in the material. A licensor may make special requests,
     such as asking that all changes be marked or described.
     Although not required by our licenses, you are encouraged to
     respect those requests where reasonable. More considerations
     for the public:
    wiki.creativecommons.org/Considerations_for_licensees

=======================================================================

Creative Commons Attribution 4.0 International Public License

By exercising the Licensed Rights (defined below), You accept and agree
to be bound by the terms and conditions of this Creative Commons
Attribution 4.0 International Public License ("Public License"). To the
extent this Public License may be interpreted as a contract, You are
granted the Licensed Rights in consideration of Your acceptance of
these terms and conditions, and the Licensor grants You such rights in
consideration of benefits the Licensor receives from making the
Licensed Material available under these terms and conditions.


Section 1 -- Definitions.

  a. Adapted Material means material subject to Copyright and Similar
     Rights that is derived from or based upon the Licensed Material
     and in which the Licensed Material is translated, altered,
     arranged, transformed, or otherwise modified in a manner requiring
     permission under the Copyright and Similar Rights held by the
     Licensor. For purposes of this Public License, where the Licensed
     Material is a musical work, performance, or sound recording,
     Adapted Material is always produced where the Licensed Material is
     synched in timed relation with a moving image.

  b. Adapter's License means the license You apply to Your Copyright
     and Similar Rights in Your contributions to Adapted Material in
     accordance with the terms and conditions of this Public License.

  c. Copyright and Similar Rights means copyright and/or similar rights
     closely related to copyright including, without limitation,
     performance, broadcast, sound recording, and Sui Generis Database
     Rights, without regard to how the rights are labeled or
     categorized. For purposes of this Public License, the rights
     specified in Section 2(b)(1)-(2) are not Copyright and Similar
     Rights.

  d. Effective Technological Measures means those measures that, in the
     absence of proper authority, may not be circumvented under laws
     fulfilling obligations under Article 11 of the WIPO Copyright
     Treaty adopted on December 20, 1996, and/or similar international
     agreements.

  e. Exceptions and Limitations means fair use, fair dealing, and/or
     any other exception or limitation to Copyright and Similar Rights
     that applies to Your use of the Licensed Material.

  f. Licensed Material means the artistic or literary work, database,
     or other material to which the Licensor applied this Public
     License.

  g. Licensed Rights means the rights granted to You subject to the
     terms and conditions of this Public License, which are limited to
     all Copyright and Similar Rights that apply to Your use of the
     Licensed Material and that the Licensor has authority to license.

  h. Licensor means the individual(s) or entity(ies) granting rights
     under this Public License.

  i. Share means to provide material to the public by any means or
     process that requires permission under the Licensed Rights, such
     as reproduction, public display, public performance, distribution,
     dissemination, communication, or importation, and to make material
     available to the public including in ways that members of the
     public may access the material from a place and at a time
     individually chosen by them.

  j. Sui Generis Database Rights means rights other than copyright
     resulting from Directive 96/9/EC of the European Parliament and of
     the Council of 11 March 1996 on the legal protection of databases,
     as amended and/or succeeded, as well as other essentially
     equivalent rights anywhere in the world.

  k. You means the individual or entity exercising the Licensed Rights
     under this Public License. Your has a corresponding meaning.


Section 2 -- Scope.

  a. License grant.

       1. Subject to the terms and conditions of this Public License,
          the Licensor hereby grants You a worldwide, royalty-free,
          non-sublicensable, non-exclusive, irrevocable license to
          exercise the Licensed Rights in the Licensed Material to:

            a. reproduce and Share the Licensed Material, in whole or
               in part; and

            b. produce, reproduce, and Share Adapted Material.

       2. Exceptions and Limitations. For the avoidance of doubt, where
          Exceptions and Limitations apply to Your use, this Public
          License does not apply, and You do not need to comply with
          its terms and conditions.

       3. Term. The term of this Public License is specified in Section
          6(a).

       4. Media and formats; technical modifications allowed. The
          Licensor authorizes You to exercise the Licensed Rights in
          all media and formats whether now known or hereafter created,
          and to make technical modifications necessary to do so. The
          Licensor waives and/or agrees not to assert any right or
          authority to forbid You from making technical modifications
          necessary to exercise the Licensed Rights, including
          technical modifications necessary to circumvent Effective
          Technological Measures. For purposes of this Public License,
          simply making modifications authorized by this Section 2(a)
          (4) never produces Adapted Material.

       5. Downstream recipients.

            a. Offer from the Licensor -- Licensed Material. Every
               recipient of the Licensed Material automatically
               receives an offer from the Licensor to exercise the
               Licensed Rights under the terms and conditions of this
               Public License.

            b. No downstream restrictions. You may not offer or impose
               any additional or different terms or conditions on, or
               apply any Effective Technological Measures to, the
               Licensed Material if doing so restricts exercise of the
               Licensed Rights by any recipient of the Licensed
               Material.

       6. No endorsement. Nothing in this Public License constitutes or
          may be construed as permission to assert or imply that You
          are, or that Your use of the Licensed Material is, connected
          with, or sponsored, endorsed, or granted official status by,
          the Licensor or others designated to receive attribution as
          provided in Section 3(a)(1)(A)(i).

  b. Other rights.

       1. Moral rights, such as the right of integrity, are not
          licensed under this Public License, nor are publicity,
          privacy, and/or other similar personality rights; however, to
          the extent possible, the Licensor waives and/or agrees not to
          assert any such rights held by the Licensor to the limited
          extent necessary to allow You to exercise the Licensed
          Rights, but not otherwise.

       2. Patent and trademark rights are not licensed under this
          Public License.

       3. To the extent possible, the Licensor waives any right to
          collect royalties from You for the exercise of the Licensed
          Rights, whether directly or through a collecting society
          under any voluntary or waivable statutory or compulsory
          licensing scheme. In all other cases the Licensor expressly
          reserves any right to collect such royalties.


Section 3 -- License Conditions.

Your exercise of the Licensed Rights is expressly made subject to the
following conditions.

  a. Attribution.

       1. If You Share the Licensed Material (including in modified
          form), You must:

            a. retain the following if it is supplied by the Licensor
               with the Licensed Material:

                 i. identification of the creator(s) of the Licensed
                    Material and any others designated to receive
                    attribution, in any reasonable manner requested by
                    the Licensor (including by pseudonym if
                    designated);

                ii. a copyright notice;

               iii. a notice that refers to this Public License;

                iv. a notice that refers to the disclaimer of
                    warranties;

                 v. a URI or hyperlink to the Licensed Material to the
                    extent reasonably practicable;

            b. indicate if You modified the Licensed Material and
               retain an indication of any previous modifications; and

            c. indicate the Licensed Material is licensed under this
               Public License, and include the text of, or the URI or
               hyperlink to, this Public License.

       2. You may satisfy the conditions in Section 3(a)(1) in any
          reasonable manner based on the medium, means, and context in
          which You Share the Licensed Material. For example, it may be
          reasonable to satisfy the conditions by providing a URI or
          hyperlink to a resource that includes the required
          information.

       3. If requested by the Licensor, You must remove any of the
          information required by Section 3(a)(1)(A) to the extent
          reasonably practicable.

       4. If You Share Adapted Material You produce, the Adapter's
          License You apply must not prevent recipients of the Adapted
          Material from complying with this Public License.


Section 4 -- Sui Generis Database Rights.

Where the Licensed Rights include Sui Generis Database Rights that
apply to Your use of the Licensed Material:

  a. for the avoidance of doubt, Section 2(a)(1) grants You the right
     to extract, reuse, reproduce, and Share all or a substantial
     portion of the contents of the database;

  b. if You include all or a substantial portion of the database
     contents in a database in which You have Sui Generis Database
     Rights, then the database in which You have Sui Generis Database
     Rights (but not its individual contents) is Adapted Material; and

  c. You must comply with the conditions in Section 3(a) if You Share
     all or a substantial portion of the contents of the database.

For the avoidance of doubt, this Section 4 supplements and does not
replace Your obligations under this Public License where the Licensed
Rights include other Copyright and Similar Rights.


Section 5 -- Disclaimer of Warranties and Limitation of Liability.

  a. UNLESS OTHERWISE SEPARATELY UNDERTAKEN BY THE LICENSOR, TO THE
     EXTENT POSSIBLE, THE LICENSOR OFFERS THE LICENSED MATERIAL AS-IS
     AND AS-AVAILABLE, AND MAKES NO REPRESENTATIONS OR WARRANTIES OF
     ANY KIND CONCERNING THE LICENSED MATERIAL, WHETHER EXPRESS,
     IMPLIED, STATUTORY, OR OTHER. THIS INCLUDES, WITHOUT LIMITATION,
     WARRANTIES OF TITLE, MERCHANTABILITY, FITNESS FOR A PARTICULAR
     PURPOSE, NON-INFRINGEMENT, ABSENCE OF LATENT OR OTHER DEFECTS,
     ACCURACY, OR THE PRESENCE OR ABSENCE OF ERRORS, WHETHER OR NOT
     KNOWN OR DISCOVERABLE. WHERE DISCLAIMERS OF WARRANTIES ARE NOT
     ALLOWED IN FULL OR IN PART, THIS DISCLAIMER MAY NOT APPLY TO YOU.

  b. TO THE EXTENT POSSIBLE, IN NO EVENT WILL THE LICENSOR BE LIABLE
     TO YOU ON ANY LEGAL THEORY (INCLUDING, WITHOUT LIMITATION,
     NEGLIGENCE) OR OTHERWISE FOR ANY DIRECT, SPECIAL, INDIRECT,
     INCIDENTAL, CONSEQUENTIAL, PUNITIVE, EXEMPLARY, OR OTHER LOSSES,
     COSTS, EXPENSES, OR DAMAGES ARISING OUT OF THIS PUBLIC LICENSE OR
     USE OF THE LICENSED MATERIAL, EVEN IF THE LICENSOR HAS BEEN
     ADVISED OF THE POSSIBILITY OF SUCH LOSSES, COSTS, EXPENSES, OR
     DAMAGES. WHERE A LIMITATION OF LIABILITY IS NOT ALLOWED IN FULL OR
     IN PART, THIS LIMITATION MAY NOT APPLY TO YOU.

  c. The disclaimer of warranties and limitation of liability provided
     above shall be interpreted in a manner that, to the extent
     possible, most closely approximates an absolute disclaimer and
     waiver of all liability.


Section 6 -- Term and Termination.

  a. This Public License applies for the term of the Copyright and
     Similar Rights licensed here. However, if You fail to comply with
     this Public License, then Your rights under this Public License
     terminate automatically.

  b. Where Your right to use the Licensed Material has terminated under
     Section 6(a), it reinstates:

       1. automatically as of the date the violation is cured, provided
          it is cured within 30 days of Your discovery of the
          violation; or

       2. upon express reinstatement by the Licensor.

     For the avoidance of doubt, this Section 6(b) does not affect any
     right the Licensor may have to seek remedies for Your violations
     of this Public License.

  c. For the avoidance of doubt, the Licensor may also offer the
     Licensed Material under separate terms or conditions or stop
     distributing the Licensed Material at any time; however, doing so
     will not terminate this Public License.

  d. Sections 1, 5, 6, 7, and 8 survive termination of this Public
     License.


Section 7 -- Other Terms and Conditions.

  a. The Licensor shall not be bound by any additional or different
     terms or conditions communicated by You unless expressly agreed.

  b. Any arrangements, understandings, or agreements regarding the
     Licensed Material not stated herein are separate from and
     independent of the terms and conditions of this Public License.


Section 8 -- Interpretation.

  a. For the avoidance of doubt, this Public License does not, and
     shall not be interpreted to, reduce, limit, restrict, or impose
     conditions on any use of the Licensed Material that could lawfully
     be made without permission under this Public License.

  b. To the extent possible, if any provision of this Public License is
     deemed unenforceable, it shall be automatically reformed to the
     minimum extent necessary to make it enforceable. If the provision
     cannot be reformed, it shall be severed from this Public License
     without affecting the enforceability of the remaining terms and
     conditions.

  c. No term or condition of this Public License will be waived and no
     failure to comply consented to unless expressly agreed to by the
     Licensor.

  d. Nothing in this Public License constitutes or may be interpreted
     as a limitation upon, or waiver of, any privileges and immunities
     that apply to the Licensor or You, including from the legal
     processes of any jurisdiction or authority.


=======================================================================

Creative Commons is not a party to its public
licenses. Notwithstanding, Creative Commons may elect to apply one of
its public licenses to material it publishes and in those instances
will be considered the “Licensor.” The text of the Creative Commons
public licenses is dedicated to the public domain under the CC0 Public
Domain Dedication. Except for the limited purpose of indicating that
material is shared under a Creative Commons public license or as
otherwise permitted by the Creative Commons policies published at
creativecommons.org/policies, Creative Commons does not authorize the
use of the trademark "Creative Commons" or any other trademark or logo
of Creative Commons without its prior written consent including,
without limitation, in connection with any unauthorized modifications
to any of its public licenses or any other arrangements,
understandings, or agreements concerning use of licensed material. For
the avoidance of doubt, this paragraph does not form part of the
public licenses.

Creative Commons may be contacted at creativecommons.org.
````


#### CC0-1.0

[发布方正文](https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt)

````text
Creative Commons Legal Code

CC0 1.0 Universal

    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE
    LEGAL SERVICES. DISTRIBUTION OF THIS DOCUMENT DOES NOT CREATE AN
    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS
    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES
    REGARDING THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS
    PROVIDED HEREUNDER, AND DISCLAIMS LIABILITY FOR DAMAGES RESULTING FROM
    THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS PROVIDED
    HEREUNDER.

Statement of Purpose

The laws of most jurisdictions throughout the world automatically confer
exclusive Copyright and Related Rights (defined below) upon the creator
and subsequent owner(s) (each and all, an "owner") of an original work of
authorship and/or a database (each, a "Work").

Certain owners wish to permanently relinquish those rights to a Work for
the purpose of contributing to a commons of creative, cultural and
scientific works ("Commons") that the public can reliably and without fear
of later claims of infringement build upon, modify, incorporate in other
works, reuse and redistribute as freely as possible in any form whatsoever
and for any purposes, including without limitation commercial purposes.
These owners may contribute to the Commons to promote the ideal of a free
culture and the further production of creative, cultural and scientific
works, or to gain reputation or greater distribution for their Work in
part through the use and efforts of others.

For these and/or other purposes and motivations, and without any
expectation of additional consideration or compensation, the person
associating CC0 with a Work (the "Affirmer"), to the extent that he or she
is an owner of Copyright and Related Rights in the Work, voluntarily
elects to apply CC0 to the Work and publicly distribute the Work under its
terms, with knowledge of his or her Copyright and Related Rights in the
Work and the meaning and intended legal effect of CC0 on those rights.

1. Copyright and Related Rights. A Work made available under CC0 may be
protected by copyright and related or neighboring rights ("Copyright and
Related Rights"). Copyright and Related Rights include, but are not
limited to, the following:

  i. the right to reproduce, adapt, distribute, perform, display,
     communicate, and translate a Work;
 ii. moral rights retained by the original author(s) and/or performer(s);
iii. publicity and privacy rights pertaining to a person's image or
     likeness depicted in a Work;
 iv. rights protecting against unfair competition in regards to a Work,
     subject to the limitations in paragraph 4(a), below;
  v. rights protecting the extraction, dissemination, use and reuse of data
     in a Work;
 vi. database rights (such as those arising under Directive 96/9/EC of the
     European Parliament and of the Council of 11 March 1996 on the legal
     protection of databases, and under any national implementation
     thereof, including any amended or successor version of such
     directive); and
vii. other similar, equivalent or corresponding rights throughout the
     world based on applicable law or treaty, and any national
     implementations thereof.

2. Waiver. To the greatest extent permitted by, but not in contravention
of, applicable law, Affirmer hereby overtly, fully, permanently,
irrevocably and unconditionally waives, abandons, and surrenders all of
Affirmer's Copyright and Related Rights and associated claims and causes
of action, whether now known or unknown (including existing as well as
future claims and causes of action), in the Work (i) in all territories
worldwide, (ii) for the maximum duration provided by applicable law or
treaty (including future time extensions), (iii) in any current or future
medium and for any number of copies, and (iv) for any purpose whatsoever,
including without limitation commercial, advertising or promotional
purposes (the "Waiver"). Affirmer makes the Waiver for the benefit of each
member of the public at large and to the detriment of Affirmer's heirs and
successors, fully intending that such Waiver shall not be subject to
revocation, rescission, cancellation, termination, or any other legal or
equitable action to disrupt the quiet enjoyment of the Work by the public
as contemplated by Affirmer's express Statement of Purpose.

3. Public License Fallback. Should any part of the Waiver for any reason
be judged legally invalid or ineffective under applicable law, then the
Waiver shall be preserved to the maximum extent permitted taking into
account Affirmer's express Statement of Purpose. In addition, to the
extent the Waiver is so judged Affirmer hereby grants to each affected
person a royalty-free, non transferable, non sublicensable, non exclusive,
irrevocable and unconditional license to exercise Affirmer's Copyright and
Related Rights in the Work (i) in all territories worldwide, (ii) for the
maximum duration provided by applicable law or treaty (including future
time extensions), (iii) in any current or future medium and for any number
of copies, and (iv) for any purpose whatsoever, including without
limitation commercial, advertising or promotional purposes (the
"License"). The License shall be deemed effective as of the date CC0 was
applied by Affirmer to the Work. Should any part of the License for any
reason be judged legally invalid or ineffective under applicable law, such
partial invalidity or ineffectiveness shall not invalidate the remainder
of the License, and in such case Affirmer hereby affirms that he or she
will not (i) exercise any of his or her remaining Copyright and Related
Rights in the Work or (ii) assert any associated claims and causes of
action with respect to the Work, in either case contrary to Affirmer's
express Statement of Purpose.

4. Limitations and Disclaimers.

 a. No trademark or patent rights held by Affirmer are waived, abandoned,
    surrendered, licensed or otherwise affected by this document.
 b. Affirmer offers the Work as-is and makes no representations or
    warranties of any kind concerning the Work, express, implied,
    statutory or otherwise, including without limitation warranties of
    title, merchantability, fitness for a particular purpose, non
    infringement, or the absence of latent or other defects, accuracy, or
    the present or absence of errors, whether or not discoverable, all to
    the greatest extent permissible under applicable law.
 c. Affirmer disclaims responsibility for clearing rights of other persons
    that may apply to the Work or any use thereof, including without
    limitation any person's Copyright and Related Rights in the Work.
    Further, Affirmer disclaims responsibility for obtaining any necessary
    consents, permissions or other rights required for any use of the
    Work.
 d. Affirmer understands and acknowledges that Creative Commons is not a
    party to this document and has no duty or obligation with respect to
    this CC0 or use of the Work.
````


- MIT 正文见上文同名小节。

#### Unicode-3.0

[发布方正文](https://www.unicode.org/license.txt)

````text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2026 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
````
