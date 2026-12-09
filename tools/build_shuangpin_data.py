# -*- coding: utf-8 -*-
"""
双拼方案数据：唯一数据源 + 校验 + 生成。

运行：python tools/build_shuangpin_data.py
产出：
  data/shuangpin_schemes.json   输入法读取用的方案定义
  data/pinyin_syllables.json    普通话音节、声母、韵母和生僻标记
  data/fixtures/shuangpin_vectors.json  各方案的音节编码测试向量
  docs/双拼键位对照表.md          自动生成的对照表、重码检查、小鹤/微软专项分析

键位数据来源（2026-12-07 抓取核对）：
  A. 双拼练习（BlueSky-07/Shuang）src/scheme/*.js  —— 逐键映射，19 个方案
  B. 中文维基百科「双拼」词条的键位图                 —— 11 个方案
  C. RIME rime-double-pinyin 的 double_pinyin_flypy / double_pinyin_mspy schema
  D. 小鹤官网帮助 https://flypy.cc/help/#/up         —— 小鹤键位口诀与零声母规则
约定：ü 写作 v；lüe/nüe 的韵母写作 ve；jue/que/xue/yue 的韵母写作 ue。
"""
import itertools
import json
import os
from collections import defaultdict
from pathlib import Path

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# ---------------------------------------------------------------------------
# 普通话音节表（不带声调），用于校验每个方案能否覆盖全部音节、有没有重码
# ---------------------------------------------------------------------------
SYLLABLES = """
a o e ai ei ao ou an en ang eng er
ba bo bai bei bao ban ben bang beng bi bie biao bian bin bing bu
pa po pai pei pao pou pan pen pang peng pi pie piao pian pin ping pu
ma mo me mai mei mao mou man men mang meng mi mie miao miu mian min ming mu
fa fo fei fou fan fen fang feng fu
da de dai dei dao dou dan den dang deng dong di dia die diao diu dian ding du duo dui duan dun
ta te tai tao tou tan tang teng tong ti tie tiao tian ting tu tuo tui tuan tun
na ne nai nei nao nou nan nen nang neng nong ni nie niao niu nian nin niang ning nu nuo nuan nv nve
la lo le lai lei lao lou lan lang leng long li lia lie liao liu lian lin liang ling lu luo luan lun lv lve
ga ge gai gei gao gou gan gen gang geng gong gu gua guo guai gui guan gun guang
ka ke kai kei kao kou kan ken kang keng kong ku kua kuo kuai kui kuan kun kuang
ha he hai hei hao hou han hen hang heng hong hu hua huo huai hui huan hun huang
ji jia jie jiao jiu jian jin jiang jing jiong ju jue juan jun
qi qia qie qiao qiu qian qin qiang qing qiong qu que quan qun
xi xia xie xiao xiu xian xin xiang xing xiong xu xue xuan xun
zha zhe zhi zhai zhei zhao zhou zhan zhen zhang zheng zhong zhu zhua zhuo zhuai zhui zhuan zhun zhuang
cha che chi chai chao chou chan chen chang cheng chong chu chua chuo chuai chui chuan chun chuang
sha she shi shai shei shao shou shan shen shang sheng shu shua shuo shuai shui shuan shun shuang
re ri rao rou ran ren rang reng rong ru rua ruo rui ruan run
za ze zi zai zei zao zou zan zen zang zeng zong zu zuo zui zuan zun
ca ce ci cai cao cou can cen cang ceng cong cu cuo cui cuan cun
sa se si sai sao sou san sen sang seng song su suo sui suan sun
ya yo ye yao you yan yin yang ying yong yi yu yue yuan yun
wa wo wai wei wan wen wang weng wu
""".split()

# 极少用的音节：撞码时只算「生僻」
RARE = {"den", "dia", "kei", "zhei", "rua", "nou", "lo", "yo"}

FINALS = ("a o e i u v ai ei ao ou an en ang eng ong "
          "ia ie iao iu ian in iang ing iong "
          "ua uo uai ui uan un uang ue ve").split()

ZERO_SYLLABLES = "a o e ai ei ao ou an en ang eng er".split()


def split_syllable(s):
    for ini in ("zh", "ch", "sh"):
        if s.startswith(ini):
            return ini, s[2:]
    if s[0] in "bpmfdtnlgkhjqxrzcsyw":
        return s[0], s[1:]
    return "", s


# ---------------------------------------------------------------------------
# 方案定义
# finals 里的值：一个键，或多个键的列表（第一个为标准写法，其余为兼容写法）
# zero：零声母音节 -> 编码（同上）
# overrides：个别音节的特殊编码（大牛、键道等）
# jqxy_u_alt_v：ju/qu/xu/yu 也可用 ü 所在键输入（RIME 的写法）
# ---------------------------------------------------------------------------
def S(**kw):
    return kw


# 对照表里「零声母」一行用的短标签
ZERO_SHORT = dict(weiruan="固定 O", xiaohe="小鹤式", sougou="固定 O", ziranma="小鹤式", ziguang="固定 O",
                  zhinengabc="固定 O", pinyinjiajia="首字母+键", guobiao="固定 A", yage="未知",
                  xiaolang="小鹤式/U", daniu="固定 E", xiaoguan="小鹤式或 O", baiyun="小鹤式",
                  lantian="小鹤式", xiaoyue="小鹤式", xingkong="固定 V", yunbiao="固定 E", jiandao3="X 引导")


SCHEMES = [
    S(id="weiruan", name="微软双拼", tier="主流", focus=True,
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="y",
                  ai="l", ei="z", ao="k", ou="b", an="j", en="f", ang="h", eng="g", ong="s",
                  ia="w", ie="x", iao="c", iu="q", ian="m", **{"in": "n"}, iang="d", ing=";", iong="s",
                  ua="w", uo="o", uai="y", ui="v", uan="r", un="p", uang="d",
                  ue=["t", "v"], ve=["v", "t"]),
      zero=dict(a="oa", o="oo", e="oe", ai="ol", ei="oz", ao="ok", ou="ob",
                an="oj", en="of", ang="oh", eng="og", er="or"),
      zero_rule="固定零声母：O + 韵母所在键（啊=oa，哦=oo，二=or）",
      jqxy_u_alt_v=True,
      builtin=["Windows 微软拼音", "iOS（11.3 起）", "搜狗/QQ/百度等第三方输入法", "RIME"],
      verified="维基 / 双拼练习 / RIME 三处一致；微软官网只说明了 Shift+U、Shift+V、Shift+; 的模式键",
      notes=["ing 在分号键 ;，是唯一用到非字母键的主流方案之一（紫光也是）",
             "ü 在 Y：绿=ly，女=ny",
             "üe：老版本 jue/que/xue/yue 打 T、lüe/nüe 打 V；Windows 10 新版起两键都认（与搜狗双拼兼容）",
             "开双拼后 u、v、; 都被占用，微软拼音的 U 模式、V 模式、人名模式改为 Shift+U、Shift+V、Shift+;"]),

    S(id="xiaohe", name="小鹤双拼", tier="主流", focus=True,
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="d", ei="w", ao="c", ou="z", an="j", en="f", ang="h", eng="g", ong="s",
                  ia="x", ie="p", iao="n", iu="q", ian="m", **{"in": "b"}, iang="l", ing="k", iong="s",
                  ua="x", uo="o", uai="k", ui="v", uan="r", un="y", uang="l",
                  ue="t", ve="t"),
      zero=dict(a="aa", o="oo", e="ee", ai=["ai", "ad"], ei=["ei", "ew"], ao=["ao", "ac"],
                ou=["ou", "oz"], an=["an", "aj"], en=["en", "ef"], ang="ah", eng="eg", er="er"),
      zero_rule="以韵母首字母为零声母：单字母韵母双击（aa/oo/ee），双字母音节照全拼打（ai/en/ou/er），三字母音节为首字母+韵母键（ang=ah，eng=eg）",
      jqxy_u_alt_v=True,
      builtin=["搜狗/QQ/百度/微信等第三方输入法", "iOS（12.1.1 起）", "RIME"],
      verified="维基 / 双拼练习 / RIME 三处一致，并与小鹤官网口诀、零声母规则核对",
      notes=["双字母零声母音节也可按「首字母+韵母键」打（ai=ad、an=aj 等），维基注释与 RIME 都支持，表里作为兼容写法",
             "ü 与 ui 同在 V：绿=lv，对=dv（声母不同，不会混）",
             "小鹤音形 = 小鹤双拼两码 + 两码字形；只用双拼时形码可当辅助码",
             "官网建议的不会读的字：键入 `（1 左边）代替双拼，再打形码查字"]),

    S(id="sougou", name="搜狗双拼", tier="主流",
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="y",
                  ai="l", ei="z", ao="k", ou="b", an="j", en="f", ang="h", eng="g", ong="s",
                  ia="w", ie="x", iao="c", iu="q", ian="m", **{"in": "n"}, iang="d", ing=";", iong="s",
                  ua="w", uo="o", uai="y", ui="v", uan="r", un="p", uang="d",
                  ue="t", ve="t"),
      zero=dict(a="oa", o="oo", e="oe", ai="ol", ei="oz", ao="ok", ou="ob",
                an="oj", en="of", ang="oh", eng="og", er="or"),
      zero_rule="固定零声母：O + 韵母所在键",
      builtin=["搜狗输入法", "iOS（11.3 起）"],
      verified="维基 / 双拼练习一致",
      notes=["与微软双拼几乎相同，区别只在 üe 统一放 T"]),

    S(id="ziranma", name="自然码", tier="主流",
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="l", ei="z", ao="k", ou="b", an="j", en="f", ang="h", eng="g", ong="s",
                  ia="w", ie="x", iao="c", iu="q", ian="m", **{"in": "n"}, iang="d", ing="y", iong="s",
                  ua="w", uo="o", uai="y", ui="v", uan="r", un="p", uang="d",
                  ue="t", ve="t"),
      zero=dict(a="aa", o="oo", e="ee", ai="ai", ei="ei", ao="ao", ou="ou",
                an="an", en="en", ang="ah", eng="eg", er="er"),
      zero_rule="同小鹤：单字母双击，双字母照打，三字母首字母+韵母键",
      builtin=["Windows 微软拼音", "iOS（16 起）", "搜狗等第三方输入法"],
      verified="维基 / 双拼练习一致",
      notes=["历史最久的双拼之一，也是音形码（有官方辅助码）"]),

    S(id="ziguang", name="紫光双拼（华宇）", tier="主流",
      initials={"zh": "u", "ch": "a", "sh": "i"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="p", ei="k", ao="q", ou="z", an="r", en="w", ang="s", eng="t", ong="h",
                  ia="x", ie="d", iao="b", iu="j", ian="f", **{"in": "y"}, iang="g", ing=";", iong="h",
                  ua="x", uo="o", uai="y", ui="n", uan="l", un="m", uang="g",
                  ue="n", ve="n"),
      zero=dict(a="oa", o="oo", e="oe", ai="op", ei="ok", ao="oq", ou="oz",
                an="or", en="ow", ang="os", eng="ot", er="oj"),
      zero_rule="固定零声母：O + 韵母所在键",
      builtin=["华宇（紫光）拼音", "搜狗等第三方输入法"],
      verified="维基 / 双拼练习一致",
      notes=["ch 在 A、sh 在 I、zh 在 U，与多数方案不同", "ing 在分号键"]),

    S(id="zhinengabc", name="智能ABC", tier="主流",
      initials={"zh": "a", "ch": "e", "sh": "v"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="l", ei="q", ao="k", ou="b", an="j", en="f", ang="h", eng="g", ong="s",
                  ia="d", ie="x", iao="z", iu="r", ian="w", **{"in": "c"}, iang="t", ing="y", iong="s",
                  ua="d", uo="o", uai="c", ui="m", uan="p", un="n", uang="t",
                  ue=["m", "v"], ve=["m", "v"]),
      zero=dict(a="oa", o="oo", e="oe", ai="ol", ei="oq", ao="ok", ou="ob",
                an="oj", en="of", ang="oh", eng="og", er="or"),
      zero_rule="固定零声母：O + 韵母所在键",
      builtin=["macOS 默认双拼", "Windows 微软拼音", "搜狗等第三方输入法"],
      verified="维基 / 双拼练习一致",
      notes=["zh 在 A、ch 在 E、sh 在 V", "üe 在 M（部分输入法也认 V）"]),

    S(id="pinyinjiajia", name="拼音加加", tier="主流",
      initials={"zh": "v", "ch": "u", "sh": "i"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="s", ei="w", ao="d", ou="p", an="f", en="r", ang="g", eng="t", ong="y",
                  ia="b", ie="m", iao="k", iu="n", ian="j", **{"in": "l"}, iang="h", ing="q", iong="y",
                  ua="b", uo="o", uai="x", ui="v", uan="c", un="z", uang="h",
                  ue="x", ve="x"),
      zero=dict(a="aa", o="oo", e="ee", ai="as", ei="ew", ao="ad", ou="op",
                an="af", en="er", ang="ag", eng="et", er="eq"),
      zero_rule="以韵母首字母为零声母 + 韵母所在键（全部按键位，不照全拼）",
      builtin=["iOS（11.3 起）", "搜狗等第三方输入法", "RIME"],
      verified="维基 / 双拼练习一致",
      notes=["ch 在 U、sh 在 I（与小鹤/微软正好相反）", "维基称加加同时兼容固定零声母写法，具体键未查到"]),

    S(id="guobiao", name="国标双拼", tier="少见",
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="k", ei="b", ao="c", ou="p", an="f", en="r", ang="g", eng="h", ong="s",
                  ia="q", ie="t", iao="m", iu="y", ian="d", **{"in": "l"}, iang="n", ing="j", iong="s",
                  ua="q", uo="o", uai="y", ui="v", uan="w", un="z", uang="n",
                  ue="x", ve="x"),
      zero=dict(a="aa", o="ao", e="ae", ai="ak", ei="ab", ao="ac", ou="ap",
                an="af", en="ar", ang="ag", eng="ah", er="al"),
      zero_rule="固定零声母：A + 韵母所在键",
      builtin=["常用输入法几乎不内置"],
      verified="维基 / 双拼练习一致",
      notes=["推荐性国家标准 GB/T 34947-2017《信息技术 汉语拼音双拼和三拼输入通用要求》"]),

    S(id="yage", name="雅歌双拼", tier="少见",
      initials={"zh": "e", "ch": "v", "sh": "i"},
      finals=dict(a="a", o="e", e="e", i="i", u="u", v="v",
                  ai="g", ei="p", ao="t", ou="k", an="l", en="h", ang="b", eng="d", ong="n",
                  ia="y", ie="j", iao="r", iu="f", ian="w", **{"in": "c"}, iang="m", ing="z", iong="n",
                  ua="w", uo="o", uai="z", ui="m", uan="x", un="s", uang="v",
                  ue="q", ve="q"),
      zero=None,
      zero_rule="未查到（er 与 eng 同在 D）",
      builtin=["常用输入法不内置"],
      verified="只有维基一处来源，未二次核对",
      notes=["音形码；o 与 e 同键，me/mo 重码（维基原注）"]),

    S(id="xiaolang", name="小浪双拼", tier="爱好者",
      initials={"zh": "e", "ch": "i", "sh": "v"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="x",
                  ai="k", ei="w", ao="s", ou="r", an="j", en="m", ang="h", eng="n", ong="l",
                  ia="k", ie="p", iao="c", iu="t", ian="f", **{"in": "d"}, iang="m", ing="v", iong="j",
                  ua="f", uo="o", uai="v", ui="d", uan="g", un="y", uang="z",
                  ue="b", ve="b"),
      zero=dict(a="aa", o="oo", e="uu", ai="ai", ei="ui", ao="ao", ou="ou",
                an="an", en="un", ang="ah", eng="un", er="ur"),
      zero_rule="a/o 开头同小鹤；e 开头音节改用 U 引导（双拼练习的数据里 en/eng 同码，存疑）",
      builtin=["常用输入法几乎不内置"],
      verified="维基 / 双拼练习的键位一致；零声母只有双拼练习一处",
      notes=["维基原注：lai/lia、nen/niang 重码"]),

    S(id="daniu", name="大牛双拼", tier="爱好者",
      initials={"zh": ["a", "o"], "ch": "i", "sh": ["u", "v"]},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="h", ei="w", ao="s", ou="r", an="d", en="k", ang="f", eng="j", ong="l",
                  ia="k", ie="p", iao="m", iu="t", ian=["c", "q"], **{"in": "b"}, iang="n", ing="g", iong="l",
                  ua="q", uo="o", uai="g", ui=["n", "v"], uan="z", un="y", uang="x",
                  ue=["h", "x"], ve="x"),
      zero=dict(a="ea", o="eo", e="ee", ai="eh", ei="ew", ao="es", ou="er",
                an="ed", en="ek", ang="ef", eng="ej", er="eu"),
      overrides=dict(juan=["jz", "jj"], jun=["jy", "jw"], quan=["qz", "qj"], qun=["qy", "qw"],
                     xuan=["xz", "xj"], xun=["xy", "xw"], yuan=["yz", "yj"], yun=["yy", "yw"]),
      zero_rule="固定零声母：E + 韵母所在键",
      builtin=["手心输入法", "落格输入法（iOS）"],
      verified="维基 / 双拼练习一致",
      notes=["zh、sh 各有两个键（A/O、U/V），部分韵母也有两个键，偏向手感优化"]),

    S(id="xiaoguan", name="开源小鹳", tier="爱好者",
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="k", ei="w", ao="c", ou="z", an="j", en="f", ang="h", eng="g", ong="s",
                  ia="x", ie="p", iao="n", iu="q", ian="m", **{"in": "b"}, iang="l", ing="d", iong="s",
                  ua="x", uo="o", uai="d", ui="v", uan="r", un="y", uang="l",
                  ue=["t", "k"], ve="t"),
      zero=dict(a=["aa", "oa"], o="oo", e=["ee", "oe"], ai=["ai", "ok"], ei=["ei", "ow"],
                ao=["ao", "oc"], ou=["ou", "oz"], an=["an", "oj"], en=["en", "of"],
                ang=["ah", "oh"], eng=["eg", "og"], er=["er", "or"]),
      zero_rule="两套都认：小鹤式，或 O + 韵母键",
      builtin=["常用输入法不内置"],
      verified="只有双拼练习一处",
      notes=["小鹤的开源仿制，D/K 两键的 ai 与 ing/uai 对调（小鹤官方码表禁止商用，故有此版）"]),

    S(id="baiyun", name="白云双拼", tier="少见",
      initials={"zh": "u", "ch": "i", "sh": "v"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="j", ei="w", ao="c", ou="s", an="d", en="k", ang="f", eng="z", ong="l",
                  ia="k", ie="p", iao="n", iu="t", ian="m", **{"in": "b"}, iang="h", ing="g", iong="l",
                  ua="x", uo="o", uai="v", ui="h", uan="r", un="y", uang="g",
                  ue="j", ve="x"),
      zero=dict(a="aa", o="oo", e="ee", ai="ai", ei="ei", ao="ao", ou="ou",
                an="an", en="en", ang="af", eng="ez", er="er"),
      zero_rule="同小鹤式",
      builtin=["常用输入法不内置"],
      verified="只有双拼练习一处",
      notes=[]),

    S(id="lantian", name="蓝天双拼", tier="少见",
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="d", ei="w", ao="c", ou="r", an="j", en="k", ang="g", eng="z", ong="s",
                  ia="k", ie="p", iao="n", iu="t", ian="m", **{"in": "x"}, iang="l", ing="f", iong="s",
                  ua="q", uo="o", uai="f", ui="v", uan="h", un="b", uang="l",
                  ue="y", ve="y"),
      zero=dict(a="aa", o="oo", e="ee", ai="ai", ei="ei", ao="ao", ou="ou",
                an="an", en="en", ang="ag", eng="eg", er="er"),
      zero_rule="同小鹤式",
      builtin=["手心输入法 PC 版", "华宇（紫光）输入法"],
      verified="只有双拼练习一处",
      notes=[]),

    S(id="xiaoyue", name="小月双拼", tier="爱好者",
      initials={"zh": "v", "ch": "i", "sh": "u"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="n", ei="w", ao="c", ou="z", an="s", en="f", ang="d", eng="g", ong="h",
                  ia="x", ie="p", iao="m", iu="q", ian="j", **{"in": "b"}, iang="l", ing="k", iong="h",
                  ua="x", uo="o", uai="k", ui="v", uan="r", un="t", uang="l",
                  ue="y", ve="y"),
      zero=dict(a="aa", o="oo", e="ee", ai="ai", ei="ei", ao="ao", ou="ou",
                an="an", en="en", ang="ad", eng="eg", er="er"),
      zero_rule="同小鹤式",
      builtin=["常用输入法不内置"],
      verified="只有双拼练习一处",
      notes=["主打手感，键位与小鹤相近"]),

    S(id="xingkong", name="星空双拼", tier="爱好者",
      initials={"zh": "z", "ch": "c", "sh": "s"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="v",
                  ai="h", ei="w", ao="k", ou="r", an="j", en="n", ang="p", eng="m", ong="l",
                  ia="s", ie="x", iao="d", iu="q", ian="f", **{"in": "b"}, iang="c", ing="g", iong="l",
                  ua="s", uo="o", uai="g", ui="v", uan="t", un="y", uang="c",
                  ue=["h", "z"], ve=["h", "z"]),
      zero=dict(a="va", o="vo", e="ve", ai="vh", ei="vw", ao="vk", ou="vr",
                an="vj", en="vn", ang="vp", eng="vm", er="vu"),
      zero_rule="固定零声母：V + 韵母所在键",
      builtin=["常用输入法不内置"],
      verified="只有双拼练习一处",
      notes=["zh/z、ch/c、sh/s 同键，平翘舌靠词库区分，不是严格的一音一码"]),

    S(id="yunbiao", name="韵标块拼", tier="爱好者",
      initials={"zh": "a", "ch": "u", "sh": "i"},
      finals=dict(a="a", o="o", e="e", i="i", u="u", v="u",
                  ai="p", ei="k", ao="c", ou="l", an="z", en="n", ang="m", eng="t", ong="h",
                  ia="j", ie="y", iao="f", iu="x", ian="q", **{"in": "b"}, iang="r", ing="g", iong="h",
                  ua="w", uo="o", uai="y", ui="v", uan="d", un="s", uang="g",
                  ue="w", ve="w"),
      zero=dict(a="ea", o="eo", e="ee", ai="ep", ei="eb", ao="ec", ou="el",
                an="ez", en="en", ang="em", eng="eh", er="er"),
      zero_rule="E 引导（双拼练习的数据里 ei=eb、eng=eh 与韵母键不一致，存疑）",
      builtin=["常用输入法不内置"],
      verified="只有双拼练习一处",
      notes=["ü 与 u 同键，lu/lü、nu/nü 重码"]),

    S(id="jiandao3", name="键道双拼 3", tier="爱好者",
      initials={"zh": ["f", "q"], "ch": ["j", "w"], "sh": "e"},
      finals=dict(a="p", o="l", e="j", i="k", u="m", v="l",
                  ai="f", ei="w", ao="z", ou="s", an="e", en="n", ang="h", eng="t", ong="y",
                  ia="p", ie="c", iao="q", iu="s", ian="d", **{"in": "b"}, iang="x", ing="g", iong="y",
                  ua="c", uo="l", uai="d", ui="b", uan="r", un="w", uang="x",
                  ue="f", ve="f"),
      zero=dict(a="xp", o="xl", e="xj", ai="xf", ei="xw", ao="xz", ou="xs",
                an="xe", en="xn", ang="xh", eng="xt", er="xm"),
      overrides=dict(ju="jl", qu="ql", xu="xl", yu="yl"),
      zero_rule="X 引导 + 韵母键（会与 x 声母音节撞码，靠顶功/形码区分）",
      builtin=["星空键道输入法"],
      verified="只有双拼练习一处",
      notes=["属于键道（顶功音形码）的音码部分；连单韵母 a/e/i/u 都重新排了键，和全拼差别最大"]),
]

# 只查到名称或简介、没有拿到可靠逐键数据的方案
NAME_ONLY = [
    ("徐氏双拼", "少见", "维基列名"),
    ("新华双拼", "少见", "维基列名"),
    ("UCDOS 双拼", "少见", "维基列名，DOS 时代"),
    ("中文之星双拼", "少见", "维基列名"),
    ("键道双拼 6", "爱好者", "双拼练习有数据，但以飞键和大量单音节特例为主，未收入 JSON"),
    ("飞猫双拼", "爱好者", "维基列名"),
    ("C 双拼", "爱好者", "按整个音节查表编码，不是「声母键+韵母键」结构，双拼练习有表，未收入"),
    ("首文双拼 / 首道双拼 / 首右双拼 / 万象双拼", "爱好者", "据少数派文章，近年爱好者用算法优化出的方案"),
]


# ---------------------------------------------------------------------------
# 编码 / 校验
# ---------------------------------------------------------------------------
def as_list(x):
    if x is None:
        return []
    return list(x) if isinstance(x, (list, tuple)) else [x]


def encode(scheme, syl):
    """返回该音节的全部编码（第一个为标准写法）。缺键时返回 None。"""
    ov = scheme.get("overrides") or {}
    if syl in ov:
        return as_list(ov[syl])
    ini, fin = split_syllable(syl)
    if ini == "":
        zero = scheme.get("zero")
        if not zero or syl not in zero:
            return None
        return as_list(zero[syl])
    ini_keys = as_list(scheme["initials"].get(ini, ini))
    fin_keys = as_list(scheme["finals"].get(fin))
    if not fin_keys:
        return None
    codes = [a + b for a, b in itertools.product(ini_keys, fin_keys)]
    if scheme.get("jqxy_u_alt_v") and ini in "jqxy" and fin == "u":
        codes += [a + b for a, b in itertools.product(ini_keys, as_list(scheme["finals"]["v"]))]
    out = []
    for c in codes:
        if c not in out:
            out.append(c)
    return out


def check(scheme):
    missing, table = [], {}
    code2syl = defaultdict(set)
    for syl in SYLLABLES:
        codes = encode(scheme, syl)
        if codes is None:
            missing.append(syl)
            continue
        table[syl] = codes
        for c in codes:
            code2syl[c].add(syl)
    primary = defaultdict(set)
    for syl, codes in table.items():
        primary[codes[0]].add(syl)
    conflicts = sorted((c, sorted(s), conflict_level(s, primary[c])) for c, s in code2syl.items() if len(s) > 1)
    bad_finals = [f for f in FINALS if f not in scheme["finals"]]
    return dict(missing=missing, table=table, code2syl=code2syl,
                conflicts=conflicts, bad_finals=bad_finals)


def conflict_level(syls, primary_syls):
    if len(primary_syls) < 2:
        return "仅兼容写法"
    if sum(s not in RARE for s in primary_syls) <= 1:
        return "生僻"
    return "常用"


# ---------------------------------------------------------------------------
# 小鹤 / 微软专项：语言识别相关
# ---------------------------------------------------------------------------
ROMAJI_2 = ("ka ki ku ke ko sa si su se so ta ti tu te to na ni nu ne no "
            "ha hi hu he ho ma mi mu me mo ya yu yo ra ri ru re ro wa wo "
            "ga gi gu ge go za zi zu ze zo da di du de do ba bi bu be bo "
            "pa pi pu pe po fu ji").split()

JA_WORDS = ("arigatou konnichiha watashi uketamawaru uketamawari sumimasen "
            "onegaishimasu daijoubu kudasai ganbatte yoroshiku tabemasu "
            "shitsurei ohayou sayounara hajimemashite kawaii sugoi "
            "wakarimashita mouichido tsukau nihongo kakunin otsukaresama").split()

EN_WORDS = ("the and you that have with this from they will would there "
            "their what about which when make like time just know take "
            "people into year your good some could them other than then "
            "look only come over think also back after use two how work "
            "first well way even new want because any these give day most "
            "hello input method keyboard japanese chinese english").split()


def pairs(word):
    return [word[i:i + 2] for i in range(0, len(word), 2)]


def word_valid(word, code2syl):
    ps = pairs(word)
    if len(ps[-1]) == 1:  # 奇数长度：末尾单键算作打了一半的音节
        ps = ps[:-1]
    bad = [p for p in ps if p not in code2syl]
    return not bad, bad


def keymap_md(s):
    """按键盘排列输出：每个键上放了哪个双声母、哪些韵母。"""
    on_key = defaultdict(list)
    for ini in ("zh", "ch", "sh"):
        for k in as_list(s["initials"][ini]):
            on_key[k].append(f"**{ini}**")
    for fin in FINALS:
        keys = as_list(s["finals"].get(fin))
        for i, k in enumerate(keys):
            label = fin.replace("ve", "üe").replace("v", "ü") if fin in ("v", "ve") else fin
            if i > 0:
                label += "²"  # 兼容写法
            if label not in on_key[k]:
                on_key[k].append(label)
    rows = ["qwertyuiop", "asdfghjkl;", "zxcvbnm"]
    out = ["| " + " | ".join(k.upper() for k in rows[0]) + " |", "|" + "---|" * 10]
    for idx, row in enumerate(rows):
        if idx > 0:
            out.append("| " + " | ".join(f"**{k.upper()}**" for k in row) + " |" + " |" * (10 - len(row)))
        out.append("| " + " | ".join(" ".join(on_key[k]) or " " for k in row) + " |" + " |" * (10 - len(row)))
    out.append("")
    out.append("零声母：" + s["zero_rule"] + "　（² = 兼容写法，也认）")
    return "\n".join(out)


# ---------------------------------------------------------------------------
# 输出
# ---------------------------------------------------------------------------
def build():
    results = {s["id"]: check(s) for s in SCHEMES}
    errors = []
    for s in SCHEMES:
        r = results[s["id"]]
        if r["bad_finals"]:
            errors.append(f"{s['name']} 缺韵母键：{r['bad_finals']}")
        miss = [m for m in r["missing"] if not (s.get("zero") is None and m in ZERO_SYLLABLES)]
        if miss:
            errors.append(f"{s['name']} 无法编码：{miss}")

    # ---- JSON ----
    out = dict(
        version=1,
        generated_by="tools/build_shuangpin_data.py",
        conventions={
            "v": "ü", "ve": "lüe/nüe 的韵母", "ue": "jue/que/xue/yue 的韵母",
            "多键": "列表第一个为标准写法，其余为兼容写法",
            "jqxy_u_alt_v": "ju/qu/xu/yu 也可用 ü 所在键输入",
        },
        schemes=[],
        name_only=[dict(name=n, tier=t, note=x) for n, t, x in NAME_ONLY],
    )
    for s in SCHEMES:
        r = results[s["id"]]
        out["schemes"].append(dict(
            id=s["id"], name=s["name"], tier=s["tier"], focus=bool(s.get("focus")),
            initials={k: as_list(v) for k, v in s["initials"].items()},
            finals={k: as_list(v) for k, v in s["finals"].items()},
            zero_initial=None if s.get("zero") is None else {k: as_list(v) for k, v in s["zero"].items()},
            zero_rule=s["zero_rule"],
            overrides={k: as_list(v) for k, v in (s.get("overrides") or {}).items()},
            jqxy_u_alt_v=bool(s.get("jqxy_u_alt_v")),
            builtin=s["builtin"], verified=s["verified"], notes=s["notes"],
            conflicts=[dict(code=c, syllables=sy, level=lv) for c, sy, lv in r["conflicts"]],
        ))
    os.makedirs(os.path.join(ROOT, "data"), exist_ok=True)
    with open(os.path.join(ROOT, "data", "shuangpin_schemes.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, ensure_ascii=False, indent=2)

    data_dir = Path(ROOT) / "data"
    syllables = []
    for syllable in SYLLABLES:
        initial, final = split_syllable(syllable)
        syllables.append(dict(syllable=syllable, initial=initial, final=final, rare=syllable in RARE))
    (data_dir / "pinyin_syllables.json").write_text(
        json.dumps(syllables, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n"
    )

    # check() already collects each encode() result. Empty arrays record unknown mappings.
    vectors = {
        scheme_id: {syllable: result["table"].get(syllable, []) for syllable in SYLLABLES}
        for scheme_id, result in results.items()
    }
    fixtures_dir = data_dir / "fixtures"
    fixtures_dir.mkdir(exist_ok=True)
    (fixtures_dir / "shuangpin_vectors.json").write_text(
        json.dumps(vectors, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n"
    )

    # ---- Markdown ----
    L = []
    w = L.append
    w("# 双拼键位对照表（自动生成）\n")
    w("> 由 `tools/build_shuangpin_data.py` 生成，请改脚本里的数据后重新运行，不要手改本文件。")
    w("> 记号：ü 写作 v；`ue` 指 jue/que/xue/yue 的韵母，`ve` 指 lüe/nüe；`a/b` 表示两个键都认，前者为标准写法。\n")

    def cell(v):
        v = as_list(v)
        return "/".join(x.upper() if x != ";" else ";" for x in v) if v else "—"

    for tier_title, ids in (("一、主流方案", [s["id"] for s in SCHEMES if s["tier"] == "主流"]),
                            ("二、少见与爱好者方案", [s["id"] for s in SCHEMES if s["tier"] != "主流"])):
        sch = [s for s in SCHEMES if s["id"] in ids]
        w(f"## {tier_title}\n")
        w("| 声母/韵母 | " + " | ".join(s["name"] for s in sch) + " |")
        w("|---|" + "---|" * len(sch))
        for ini in ("zh", "ch", "sh"):
            w(f"| **{ini}** | " + " | ".join(cell(s["initials"][ini]) for s in sch) + " |")
        for fin in FINALS:
            w(f"| {fin} | " + " | ".join(cell(s["finals"].get(fin)) for s in sch) + " |")
        w("| **零声母** | " + " | ".join(ZERO_SHORT[s["id"]] for s in sch) + " |")
        w("")

    w("## 三、零声母音节编码\n")
    w("| 音节 | " + " | ".join(s["name"] for s in SCHEMES) + " |")
    w("|---|" + "---|" * len(SCHEMES))
    for z in ZERO_SYLLABLES:
        row = []
        for s in SCHEMES:
            zz = s.get("zero")
            row.append("/".join(as_list(zz[z])) if zz and z in zz else "?")
        w(f"| {z} | " + " | ".join(row) + " |")
    w("")

    w("## 四、重码检查\n")
    w("对 %d 个普通话音节逐个编码，列出两个以上音节共用同一编码的情况。"
      "「常用」= 两个常用音节的标准写法相同；「生僻」= 撞码的一方是 lo 咯、den 扽、dia 嗲这类极少用的音节；"
      "「仅兼容写法」= 只有兼容写法撞上，标准写法不冲突。\n" % len(SYLLABLES))
    w("| 方案 | 无法编码的音节 | 重码 |")
    w("|---|---|---|")
    for s in SCHEMES:
        r = results[s["id"]]
        miss = [m for m in r["missing"] if not (s.get("zero") is None and m in ZERO_SYLLABLES)]
        miss_txt = "、".join(miss) if miss else ("（零声母规则未知）" if s.get("zero") is None else "无")
        if r["conflicts"]:
            cf = "；".join(f"`{c}`={'/'.join(sy)}（{lv}）" for c, sy, lv in r["conflicts"][:12])
            if len(r["conflicts"]) > 12:
                cf += f"；……共 {len(r['conflicts'])} 处"
        else:
            cf = "无"
        w(f"| {s['name']} | {miss_txt} | {cf} |")
    w("")

    # ---- 专项 ----
    w("## 五、小鹤 / 微软专项：对中英日识别的影响\n")
    focus = [s for s in SCHEMES if s.get("focus")]
    alphabet = "abcdefghijklmnopqrstuvwxyz"
    for s in focus:
        r = results[s["id"]]
        keys = alphabet + (";" if any(";" in as_list(v) for v in s["finals"].values()) else "")
        total = len(alphabet) * len(keys)
        valid = {c for c in r["code2syl"] if c[0] in alphabet}
        w(f"### {s['name']}\n")
        w(f"- 两键组合共 {total} 种（首键 26 个字母 × 次键 {len(keys)} 个键），其中 **{len(valid)} 种是合法音节编码**，"
          f"占 {len(valid) * 100 // total}%。也就是说，随手敲两个键，大概率都能被解释成一个汉字音节。")
        invalid_by_first = defaultdict(list)
        for a in alphabet:
            for b in keys:
                if a + b not in valid:
                    invalid_by_first[a].append(b)
        w("- 不合法的两键组合（出现即说明不是双拼中文，可作为英文/日文的强信号）：\n")
        w("| 首键 | 不能接的次键 |")
        w("|---|---|")
        for a in alphabet:
            bs = invalid_by_first[a]
            w(f"| {a.upper()} | {' '.join(bs) if bs else '（全部合法）'} |")
        w("")

    w("### 日语罗马字（两字母音拍）在小鹤/微软下会被解释成什么\n")
    w("两套方案里 a e i o u 作韵母时都是本键（o 键是 o/uo），所以结果相同。\n")
    hit, miss_ = [], []
    r0 = results["xiaohe"]
    r1 = results["weiruan"]
    for m in ROMAJI_2:
        a = "/".join(sorted(r0["code2syl"].get(m, [])))
        b = "/".join(sorted(r1["code2syl"].get(m, [])))
        assert a == b, (m, a, b)
        (hit if a else miss_).append((m, a))
    w(f"- **撞上中文音节的（{len(hit)} 个）**：" + "，".join(f"{m}→{a}" for m, a in hit))
    w(f"- **不是合法双拼编码的（{len(miss_)} 个，日语信号）**：" + " ".join(m for m, _ in miss_))
    w("")

    w("### 整词测试：把一个词按两键一组切开，是否每组都是合法双拼编码\n")
    w("「全部合法」意味着单看键位无法排除它是中文双拼，只能靠词库和语言模型判断。\n")
    w("| 词表 | 方案 | 全部合法的词 | 比例 | 举例（全部合法） |")
    w("|---|---|---|---|---|")
    for title, words in (("日语罗马字", JA_WORDS), ("英语常用词", EN_WORDS)):
        for s in focus:
            r = results[s["id"]]
            ok = [x for x in words if word_valid(x, r["code2syl"])[0]]
            w(f"| {title}（{len(words)} 个） | {s['name']} | {len(ok)} | {len(ok) * 100 // len(words)}% | {' '.join(ok[:10])} |")
    w("")

    with open(os.path.join(ROOT, "docs", "双拼键位对照表.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(L) + "\n")

    # ---- 把按键视角键位图填进手写的总结文档（标记之间的内容会被替换）----
    summary = os.path.join(ROOT, "docs", "双拼方案总结.md")
    if os.path.exists(summary):
        with open(summary, encoding="utf-8") as f:
            text = f.read()
        for s in SCHEMES:
            begin, end = f"<!-- BEGIN:keymap:{s['id']} -->", f"<!-- END:keymap:{s['id']} -->"
            if begin in text and end in text:
                head, rest = text.split(begin, 1)
                _, tail = rest.split(end, 1)
                text = head + begin + "\n" + keymap_md(s) + "\n" + end + tail
        with open(summary, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)

    # ---- 控制台摘要 ----
    print(f"音节数：{len(SYLLABLES)}，方案数：{len(SCHEMES)}")
    for s in SCHEMES:
        r = results[s["id"]]
        print(f"  {s['name']:<10} 缺：{len(r['missing'])}  重码：{len(r['conflicts'])}  "
              + ("；".join(f"{c}={'/'.join(sy)}({lv})" for c, sy, lv in r["conflicts"][:6])))
    if errors:
        print("\n需要检查：")
        for e in errors:
            print("  -", e)


if __name__ == "__main__":
    os.makedirs(os.path.join(ROOT, "docs"), exist_ok=True)
    build()
