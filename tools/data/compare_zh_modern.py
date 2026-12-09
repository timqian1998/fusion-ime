"""Compare staged Chinese data using the T05b FLORES tokenization and fixed probes."""

from collections import defaultdict
from itertools import product

from .compare_zh import flores_tokens
from .storage import cache_home, read_tsv
from .zh_modern import BIGRAM_NEXT, LEXICON_NEXT

MODERN_WORDS = {
    "生活": ("气哭 笑哭 打卡 外卖 网购 免密支付 快递柜 自提柜 电子发票 以旧换新 断舍离 代购 种草 囤货 "
             "无接触配送 即时零售 预制菜 共享厨房 懒人沙发 宠物友好 云养猫 电子票据 无糖茶 户外露营 上门回收"),
    "网络": ("点赞 吐槽 靠谱 刷屏 躺平 内卷 弹幕 短视频 热搜 直播带货 云监工 打工人 表情包 截图 玩梗 "
             "破防 出圈 蹲后续 网红 电子榨菜 赛博 围观 带节奏 自媒体 取关"),
    "科技": ("二维码 云计算 大数据 无人机 充电宝 智能家居 深度学习 大模型 生成式人工智能 人脸识别 智能手表 "
             "物联网 无线充电 语音助手 云盘 区块链 量子计算 摄像头 远程办公 深色模式 双重验证 向量检索 知识库 通行密钥 折叠屏"),
    "交通": ("高铁 网约车 顺风车 共享单车 无人驾驶 自动驾驶 新能源汽车 充电桩 换电站 城际铁路 磁悬浮 一卡通 "
             "电子登机牌 车道导航 实时公交 接驳车 航站楼 网约公交 预约打车 泊车辅助 轨道交通 智能网联车 低空出行 无感支付 跨城通勤"),
}
# Take the first 30 absent from both lexicons, before looking at bigram counts.
# These are productive phrases and descriptions, and the readings disambiguate polyphones.
PAIR_PROBES = (
    ("腿酸", "tui suan"), ("眼涩", "yan se"), ("挪床", "nuo chuang"),
    ("煮面", "zhu mian"), ("扫灰", "sao hui"), ("晒鞋", "shai xie"),
    ("晾衣", "liang yi"), ("洗袜", "xi wa"), ("揉面", "rou mian"),
    ("换灯", "huan deng"), ("关窗", "guan chuang"), ("拨灯", "bo deng"),
    ("擦墙", "ca qiang"), ("搬桌", "ban zhuo"), ("抹桌", "ma zhuo"),
    ("裁纸", "cai zhi"), ("裁布", "cai bu"), ("换锁", "huan suo"),
    ("找伞", "zhao san"), ("收伞", "shou san"), ("撑伞", "cheng san"),
    ("喂狗", "wei gou"), ("喂猫", "wei mao"), ("添水", "tian shui"),
    ("舀汤", "yao tang"), ("撒盐", "sa yan"), ("少糖", "shao tang"),
    ("拌面", "ban mian"), ("蒸蛋", "zheng dan"), ("剥虾", "bo xia"),
    ("挑菜", "tiao cai"), ("揉眼", "rou yan"), ("吓哭", "xia ku"),
    ("憋哭", "bie ku"), ("冻醒", "dong xing"), ("熄屏", "xi ping"),
    ("挤车", "ji che"), ("拧瓶", "ning ping"), ("背娃", "bei wa"),
    ("洗锅", "xi guo"), ("擦镜", "ca jing"), ("拿筷", "na kuai"),
)


def best_pair(reading, single_weights, counts):
    left, right = reading.split()
    combinations = product(single_weights[left].items(), single_weights[right].items())
    # Equivalent to adding the two log frequencies and log1p(count) in the decoder.
    return min(
        (-(w1 * w2 * (1 + counts.get((a, b), 0))), a + b)
        for (a, w1), (b, w2) in combinations
    )[1]


def compare(root):
    old_rows = list(read_tsv(root / "zh_lexicon_merged.tsv"))
    old = {row[0] for row in old_rows}
    new_rows = list(read_tsv(root / LEXICON_NEXT))
    new = {row[0] for row in new_rows}
    authored = {word for word, _, _, source in new_rows if source.startswith("fusion-ime-zh-modern-sentences+")}
    total_old = total_new = total_authored = 0
    for group, sample in MODERN_WORDS.items():
        words = set(sample.split())
        shared_old, shared_new = words & old, words & new
        project_hits = len(shared_new & authored)
        total_old += len(shared_old)
        total_new += len(shared_new)
        total_authored += project_hits
        print(f"{group}: {len(shared_old)}/{len(words)} → {len(shared_new)}/{len(words)}, "
              f"项目补充 {project_hits}; 新增 {' '.join(sorted(shared_new - shared_old))}")
    print(f"100词: {total_old}/100 → {total_new}/100; 项目补充 {total_authored}")

    # Use the three original dictionaries to freeze the denominator from T05b.
    vocabulary = old | {row[0] for name in ("zh_lexicon.tsv", "zh_lexicon_jieba.tsv")
                        for row in read_tsv(root / name)}
    for split in ("dev", "devtest"):
        frequencies = flores_tokens(root, split, vocabulary)
        for label, dictionary in (("old", old), ("next", new)):
            shared = frequencies.keys() & dictionary
            hits = sum(frequencies[word] for word in shared)
            print(f"FLORES {split} {label}: tokens {hits:,}/{frequencies.total():,} "
                  f"({hits / frequencies.total():.2%}); types {len(shared):,}/{len(frequencies):,} "
                  f"({len(shared) / len(frequencies):.2%})")

    single_weights = defaultdict(dict)
    for word, reading, raw_weight, _ in old_rows:
        if len(word) == 1:
            single_weights[reading][word] = max(single_weights[reading].get(word, 0), float(raw_weight))
    old_bigrams, new_bigrams = (
        {(a, b): int(count) for a, b, count in read_tsv(root / filename)}
        for filename in ("zh_bigram.tsv", BIGRAM_NEXT)
    )
    probes = [(word, reading) for word, reading in PAIR_PROBES if word not in (old | new)][:30]
    if len(probes) != 30:
        raise ValueError("Fewer than 30 probes are absent from both lexicons")
    correct_old = correct_new = 0
    for word, reading in probes + [("气哭", "qi ku")]:
        before = best_pair(reading, single_weights, old_bigrams)
        after = best_pair(reading, single_weights, new_bigrams)
        pair = tuple(word)
        print(f"{word} ({reading}): {before} → {after}; "
              f"pair count {old_bigrams.get(pair, 0)} → {new_bigrams.get(pair, 0)}")
        if word != "气哭":
            correct_old += before == word
            correct_new += after == word
    print(f"OOV first: {correct_old}/30 → {correct_new}/30")
    for word in ("气哭", "笑哭", "哭了", "吃饭", "打车"):
        print(f"{word}: single-character bigram {new_bigrams.get(tuple(word), 0)}")


if __name__ == "__main__":
    compare(cache_home() / "build")
