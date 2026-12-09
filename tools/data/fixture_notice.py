"""License notices printed with the redistributable fixtures."""

from .storage import atomic_open, read_tsv
from .ja_frequency import AUTHORS, FILENAME
from .japanese import CORE_FIXTURE_WORDS

NOTICE = """# 测试词典来源与许可

本目录的测试 TSV 是上游数据的裁剪和转换版。源快照版本见
[数据源清单](../sources.json) 和 [下载校验清单](../sources.lock.json)。

- `zh_lexicon.tsv` 取自 AOSP PinyinIME。Copyright (c) 2009,
  The Android Open Source Project。采用 Apache-2.0。转为 UTF-8，
  统一拼音表示、归一化权重并裁剪词条。[词表与署名](https://doc.qt.io/QtForMCUs/quickultralite-attribution-pinyin.html)
- `ja_lexicon.tsv` 取自 Works Applications 的 SudachiDict Small v20260723。
  采用 Apache-2.0，并保留 UniDic Consortium 等上游的数据声明。
  裁剪字段与词条，将读音转为平假名，按字典形 ID 关联活用，另为指定六个动词补写标成
  `複合形-*` 的测试词形。[SudachiDict](https://github.com/WorksApplications/SudachiDict/tree/v20260723)
- `ja_kanji_mandarin.tsv` 使用 Unicode 17.0.0 Unihan 读音、OpenCC
  ver.1.1.9 的 JPVariants 与 TSCharacters，以及 SudachiDict 的表记范围。
  裁剪字表、去调、记录字形回查路径。许可为 Unicode-3.0 及 Apache-2.0，
  分别适用于对应来源。[Unihan](https://www.unicode.org/Public/17.0.0/ucd/Unihan.zip) ·
  [OpenCC](https://github.com/BYVoid/OpenCC/tree/ver.1.1.9)
  `project` 标记项目自编的日语混打读音，许可随项目。
  [补充读音表](../ja_kanji_extra_readings.tsv)
- `radical_aux.tsv` 取自 Unicode 17.0.0 Unihan 与 CJKRadicals，
  采用 Unicode-3.0。裁剪字表，选主部首和对应基本部首的普通话首字母作辅助码。
  [CJKRadicals](https://www.unicode.org/Public/17.0.0/ucd/CJKRadicals.txt)
- `loanwords.tsv` 取自 Christopher K. Schmidt (2009), Japanese vocabulary，
  收录于 Martin Haspelmath 与 Uri Tadmor（编）的 World Loanword Database，
  Max Planck Institute for Evolutionary Anthropology, Leipzig。
  使用 Lexibank CLDF v4.0，按片假名筛选，裁剪为直接借用关系及其原词。
  [日语词库](https://wold.clld.org/vocabulary/21) ·
  [CLDF v4.0](https://doi.org/10.5281/zenodo.5139859) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)
- `loanwords_unidic.tsv` 取自 UniDic for MeCab 2.1.2。Copyright (c) 2011-2013,
  The UniDic Consortium。采用三选一中的 BSD-3-Clause，见 [BSD 许可](unidic-bsd.txt)。
  筛选外来语，按词元合并表记及词性，分出原词和括号说明，再裁剪词条。
  部分语言标记来自上列 WOLD，按日语表记和原词匹配后转换为语言代码，保留 WOLD 记录 ID。
  [UniDic 历史版本](https://clrd.ninjal.ac.jp/unidic/back_number.html#unidic_cwj)
- `en_words.tsv` 由 Tatoeba 英语句子贡献者的公开语料（2026-12-05 快照）分词、
  折叠大小写、计数和裁剪而来。采用 [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/)，
  明示 CC0 的原句适用 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)。
  [贡献者名单](tatoeba-en-authors.txt) 收录快照中有署名的贡献者。
  完整句 ID 与原句页面对应关系由构建步骤写入 `en_words.attribution.tsv`，
  可用 `https://tatoeba.org/en/sentences/show/{sentence_id}` 查询原始归因。
  [Tatoeba 导出](https://tatoeba.org/en/downloads) · [Tatoeba 使用条款](https://tatoeba.org/en/terms_of_use)

T07 的验收样本将「中国」的 `zhong guo` 权重设为 `0.003`，将 `computer` 计数设为 `3200`。
完整词典沿用来源权重。
T07c 从同一份 AOSP PinyinIME 词表补入「账号」和「欢心」，沿用归一化词频。
T08b 的回归样本来自同一批已注明许可的 AOSP、SudachiDict、Tatoeba 和 UniDic 数据。

随附 [Apache 2.0](apache-2.0.txt)、[SudachiDict LEGAL](sudachi-legal.txt)
和 [Unicode 3.0](unicode-license.txt) 正文。
"""

JA_FREQUENCY_NOTICE = """
- `ja_word_freq.tsv` 范围与 `ja_lexicon.tsv` 测试词典相同。
  使用 SudachiPy 和同版 SudachiDict Small 分词，按表记、读音及原形计数，
  再分摊原形词次及补入词典成本。语料来自 Tatoeba 日语贡献者，快照见下载校验清单，
  含公有领域 Tanaka Corpus。常规导出采用 [CC BY 2.0 FR](https://creativecommons.org/licenses/by/2.0/fr/)，
  明示 CC0 的句子适用 [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)。
  [贡献者名单](tatoeba-ja-authors.txt) 随样本附上，句 ID 与作者由构建步骤写至项目外的
  `ja_word_freq.attribution.tsv`。原句入口为 `https://tatoeba.org/en/sentences/show/{sentence_id}`。
  [Tatoeba 导出及 Tanaka Corpus 说明](https://tatoeba.org/en/downloads)
"""

ZH_CLEANUP_NOTICE = """  T05e 补入少量合并词库样本。拼音取自 Unicode Unihan、mozillazg 的
  pinyin-data/phrase-pinyin-data 及 OpenCC 简繁映射，现代词权重由 THUOCL、
  AISHELL-1 或项目自编例句校准。THUOCL 和 mozillazg 的 [MIT 许可](mit-zh-data.txt)、
  AISHELL-1 和 OpenCC 的 [Apache 2.0](apache-2.0.txt) 以及 [Unicode 3.0](unicode-license.txt)
  分别适用于对应来源。
"""

JA_CORE_NOTICE = """
T05f 补入「スマホ」「スマートフォン」「日本語」样本，词条来自 SudachiDict Core v20260723，
词频由同版 Core 对上述 Tatoeba 快照重新分词计算。随附的 SudachiDict LEGAL
含 NEologd 来源声明。
"""


def write_notice(fixtures):
    notice = fixtures / "NOTICE.md"
    with atomic_open(notice) as stream:
        text = NOTICE
        if (fixtures / "mit-zh-data.txt").is_file():
            text = text.replace("- `ja_lexicon.tsv`", ZH_CLEANUP_NOTICE + "- `ja_lexicon.tsv`")
        if (fixtures / "ja_kanji_mandarin_rare.tsv").is_file():
            text = text.replace("- `ja_kanji_mandarin.tsv` 使用",
                                "- `ja_kanji_mandarin.tsv` 与 `ja_kanji_mandarin_rare.tsv` 使用")
        if (fixtures / FILENAME).is_file() and (fixtures / AUTHORS).is_file():
            text = text.replace("\nT07 的验收样本", JA_FREQUENCY_NOTICE + "\nT07 的验收样本")
        lexicon = fixtures / "ja_lexicon.tsv"
        if lexicon.is_file() and any(row[0] in CORE_FIXTURE_WORDS for row in read_tsv(lexicon)):
            text += JA_CORE_NOTICE
        stream.write(text)
    return notice


def make_notice(fixtures, build, sources, *notices):
    paths = []
    for asset in notices:
        path = fixtures / asset.filename
        content = sources.get(asset).read_text("utf-8")
        with atomic_open(path) as stream:
            stream.write(content)
        paths.append(path)
    authors = {author for _, author in read_tsv(build / "en_words.attribution.tsv") if author}
    path = fixtures / "tatoeba-en-authors.txt"
    with atomic_open(path) as stream:
        stream.write("\n".join(sorted(authors, key=lambda name: (name.casefold(), name))) + "\n")
    paths.append(path)
    return [*paths, write_notice(fixtures)]
