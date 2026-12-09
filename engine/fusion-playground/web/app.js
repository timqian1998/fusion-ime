"use strict";

const byId = (id) => document.getElementById(id);
const keys = byId("keys");
const committed = byId("committed");
const context = byId("context");
const manualContext = byId("manual-context");
const scheme = byId("scheme");
const dictionary = byId("dictionary");
const aux = byId("aux");
const showShapeCodes = byId("show-shape-codes");
const autocorrect = byId("autocorrect");
const prediction = byId("predict-after-commit");
const japanese = byId("japanese");
const english = byId("english");
const fuzzy = byId("fuzzy");
const candidateStatus = byId("candidate-status");
const report = byId("report");
const feedbackDialog = byId("feedback-dialog");
const historyDialog = byId("history-dialog");
const storageKey = "fusion-playground-settings-v1";
const settingsVersion = 2;

let options;
let activeQuery;
let sessionId = crypto.randomUUID();
let displayed;
let feedbackSnapshot;
let manualText = "";
let keyQueue = Promise.resolve();
let pendingActions = 0;
let memoryState;
let memoryBusy = false;
let memoryDirty = true;
let memoryRead = 0;
let memoryRetryTimer;

const printableKey = /^[ -~]$/;
const namedKeys = new Set(["Backspace", "Escape", "Enter", "Tab", "ArrowLeft", "ArrowRight",
  "ArrowUp", "ArrowDown", "PageUp", "PageDown"]);

function element(tag, text, className) {
  const result = document.createElement(tag);
  if (text !== undefined) result.textContent = text;
  if (className) result.className = className;
  return result;
}

async function readJson(response) {
  const data = await response.json();
  if (!response.ok) throw new Error(data.error || "本机服务暂不可用。");
  return data;
}

function settings() {
  return {
    scheme: scheme.value,
    fuzzy: Array.from(fuzzy.querySelectorAll("input:checked"), (input) => input.value),
    aux: aux.value !== "off",
    aux_scheme: aux.value === "off" ? null : aux.value,
    show_shape_codes: showShapeCodes.checked,
    autocorrect: autocorrect.checked,
    predictAfterCommit: prediction.checked,
    japanese: japanese.checked,
    english: english.checked,
    dict: dictionary.value,
  };
}

function restoreSettings(catalog) {
  let previous = {};
  try {
    previous = JSON.parse(localStorage.getItem(storageKey)) || {};
  } catch {
    // Storage can be unavailable in private browsing.
  }
  scheme.replaceChildren(...catalog.schemes.map(({ id, name }) => new Option(name, id)));
  if (catalog.schemes.some(({ id }) => id === previous.scheme)) scheme.value = previous.scheme;
  dictionary.value = previous.version === settingsVersion && previous.dict === "fixtures" ? "fixtures" : "full";
  aux.value = previous.aux === true ? (previous.aux_scheme === "xiaohe" ? "xiaohe" : "radical") : "off";
  showShapeCodes.checked = previous.show_shape_codes === true;
  showShapeCodes.disabled = aux.value === "off";
  autocorrect.checked = previous.autocorrect !== false;
  prediction.checked = previous.predictAfterCommit === true;
  japanese.checked = previous.japanese !== false;
  english.checked = previous.english !== false;
  for (const { id, name } of catalog.fuzzy) {
    const label = element("label", undefined, "check-line");
    const input = element("input");
    input.type = "checkbox";
    input.value = id;
    input.checked = Array.isArray(previous.fuzzy) && previous.fuzzy.includes(id);
    label.append(input, name);
    fuzzy.append(label);
  }
  scheme.disabled = false;
  persistSettings();
}

function persistSettings() {
  try {
    localStorage.setItem(storageKey, JSON.stringify({ ...settings(), version: settingsVersion }));
  } catch {
    // Keep using the settings for this tab when storage is unavailable.
  }
}

function saveSettings() {
  if (!options) return;
  showShapeCodes.disabled = aux.value === "off";
  persistSettings();
  enqueue({ action: "refresh" });
}

function committedContext() {
  return Array.from(committed.value).slice(-options.max_context).join("");
}

function updateContext() {
  context.readOnly = !manualContext.checked;
  context.value = manualContext.checked ? manualText : committedContext();
}

async function queryDiagnostics({ snapshot, view } = displayed || {}) {
  if (!snapshot?.keys) {
    renderDiagnostics(null, "输入按键后查看。");
    return;
  }
  const controller = new AbortController();
  activeQuery = controller;
  renderDiagnostics(null, "等待本次查询…");
  try {
    const data = await readJson(await fetch(`/api/query?${queryParams(snapshot)}`, { signal: controller.signal }));
    if (controller.signal.aborted) return;
    const queryOrder = data.candidates.length !== view.candidates.length ||
      data.candidates.some((candidate, index) => {
        const row = view.candidates[index];
        return candidate.text !== row.text || candidate.language !== row.language ||
          candidate.covered_keys !== row.covered_keys;
      });
    renderDiagnostics(data, "没有可显示的读法。", queryOrder);
  } catch (error) {
    if (controller.signal.aborted) return;
    renderDiagnostics(null, `查询失败。${error.message}`);
  }
}

const languageNames = { zh: "中", ja: "日", en: "英", other: "其他" };
const fullLanguageNames = { zh: "中文", ja: "日语", en: "英文", other: "其他语言" };

function queryParams(snapshot) {
  const { predictAfterCommit, aux_scheme, ...current } = snapshot.settings;
  const params = new URLSearchParams({ context: snapshot.context,
    ...current, fuzzy: current.fuzzy.join(","), aux: aux_scheme ?? "off",
    show_shape_codes: current.show_shape_codes ? "1" : "0",
    autocorrect: current.autocorrect ? "1" : "0", japanese: current.japanese ? "1" : "0",
    english: current.english ? "1" : "0" });
  if (snapshot.keys) {
    params.set("keys", snapshot.keys);
    params.set("selected", snapshot.selected);
    params.set("page", snapshot.page);
  }
  return params;
}

for (const [id, key] of [["previous-candidates", "PageUp"], ["next-candidates", "PageDown"]]) {
  byId(id).addEventListener("click", () => {
    keys.focus();
    enqueue({ action: "key", key });
  });
}

function renderCandidates(page) {
  const sources = {
    Dictionary: "词典", UserDictionary: "用户词典", DictionaryPrefix: "词典补全",
    MixedReading: "混打", RareMixedReading: "生僻读音混打", Kana: "罗马字转假名",
    PinyinOnly: "普通话读音", Loanword: "外来语", LoanwordByOriginal: "外来语原词匹配",
    RawInput: "原样按键", LongWordPrediction: "长词联想", AfterCommitPrediction: "上屏后联想",
  };
  const items = (page?.view.candidates || []).map((candidate, index) => {
    const entry = element("li");
    const button = element("button");
    button.type = "button";
    button.title = [...new Set((candidate.origins || [candidate]).map(({ language, source }) =>
      [fullLanguageNames[language], source === "Autocorrect" ? "" : (sources[source] ?? source)].filter(Boolean).join(" · ")))].join("\n");
    const text = element("span", candidate.text);
    if (candidate.language === "ja") text.lang = "ja";
    if (candidate.language === "zh") text.lang = "zh-CN";
    button.append(element("span", String(index + 1), "candidate-index"), text);
    if (candidate.language === "ja") {
      if (candidate.needs_kana_note) {
        const reading = element("small", candidate.reading);
        reading.lang = "ja";
        button.append(reading);
      }
      if (candidate.annotation) button.append(element("small", candidate.annotation));
    } else if (candidate.shape_note) {
      button.append(element("small", candidate.shape_note));
    }
    button.addEventListener("click", () => {
      keys.focus();
      enqueue({ action: "select", index }, page);
    });
    button.addEventListener("mousedown", (event) => event.preventDefault());
    entry.append(button);
    return entry;
  });
  byId("candidates").replaceChildren(...items);
}

function readingList(id, rows, display, message) {
  const target = byId(id);
  if (!rows?.length) {
    target.textContent = message;
    return;
  }
  const list = element("ol");
  for (const entry of rows) {
    const item = element("li");
    item.append(element("span", display(entry), "reading"), element("span", `代价 ${entry.cost}`, "cost"));
    list.append(item);
  }
  target.replaceChildren(list);
}

function renderDiagnostics(data, message, queryOrder = false) {
  byId("elapsed").textContent = data ? `${data.elapsed_us} μs` : "—";
  readingList("pinyin", data?.pinyin.paths, (path) => path.edges.map((edge, index) => {
    const hint = { Fuzzy: "模糊", Initial: "简拼", Incomplete: "未完成" }[edge.kind];
    const details = [hint, edge.auxiliary && `辅码 ${edge.auxiliary}`].filter(Boolean);
    return path.syllables[index] + (details.length ? `〔${details.join(" · ")}〕` : "");
  }).join(" "), data?.pinyin.message || message);
  readingList("romaji", data?.romaji.readings, (reading) =>
    (reading.hiragana || "…") + (reading.incomplete ? "〔尾部未完成〕" : ""), data?.romaji.message || message);
  for (const language of ["zh", "ja", "en"]) {
    const lane = data?.lanes[language];
    const target = byId(`lane-${language}`);
    target.textContent = lane ? (lane.map((candidate) =>
      candidate.annotation && candidate.annotation !== candidate.text ? `${candidate.text} ${candidate.annotation}` : candidate.text).join("、") || "暂无候选") : "暂无候选";
  }
  const ranking = data?.ranking;
  const note = queryOrder ? "以下序号对应调试查询结果。\n" : "";
  byId("ranking").textContent = ranking && data.candidates.length ? note + describeRanking(ranking, data) : message;
}

function describeRanking(ranking, data) {
  const names = {
    context: "光标前文字", uppercase: "含大写", chinese_spelling: "中文特有拼写",
    japanese_spelling: "日语特有拼写", english_spelling: "英文特有拼写",
    dictionary_word: "整词命中", common_word: "语言内常用词", composed_sentence: "整句",
    supported_chinese_composition: "常见搭配支持整句", weak_chinese_composition: "整句缺少常见搭配",
    mixed_reading: "混打命中", fuzzy_pinyin: "模糊音", auxiliary_code: "辅助码",
    pinyin_only: "纯拼音匹配（日语不加分）", loanword_by_original: "按外来语原词命中",
    weak_vowel: "零碎单音节", initials: "简拼", prefix: "前缀", full_pinyin: "完整全拼",
    legal_shuangpin: "合法双拼", complete_romaji: "完整罗马字", loanword_counterpart: "外来语原词",
    shared_foreign_match: "日英都命中",
    app_habit: "应用内习惯", letter_pattern: "常见字母组合", selection_history: "上次选择",
  };
  const reasons = {
    forced_language: "手动换语言", selection_history: "采用上次选择", confidence: "置信度最高",
    chinese_margin: `外语领先未超过 ${ranking.chinese_margin} 分，中文优先`,
    foreign_tie_break: "日英同分，采用默认顺序",
    japanese_over_weak_chinese: "完整日语读法优先于弱中文读法",
    english_original_loanword: "英文原词在前，日语外来语紧随",
  };
  const lines = ranking.languages.map(({ language, available, score, signals }) => {
    const details = signals.map(({ kind, points }) => points ? `${names[kind]} ${points > 0 ? "+" : ""}${points}` : names[kind]);
    return `${languageNames[language]} ${available ? score : "无候选"}${details.length ? ` · ${details.join("、")}` : ""}`;
  });
  const first = data.candidates[0];
  const correctedFirst = (data.page ?? 1) === 1 && first.source === "Autocorrect";
  const firstLanguage = correctedFirst ? first.language : ranking.language_order[0];
  const firstReason = correctedFirst ? first.annotation : reasons[ranking.winner_reason] ?? ranking.winner_reason;
  lines.push(`前文 ${languageNames[ranking.context_language]} · 首位 ${languageNames[firstLanguage]} · ${firstReason}`);
  if (ranking.exact_match_lanes.length) lines.push(`有完整命中 ${ranking.exact_match_lanes.map((lang) => languageNames[lang]).join("、")}`);
  if (ranking.short_kana) lines.push(`保留单拍平假名「${ranking.short_kana}」`);
  const placement = {
    winning_language: "首选语言", dictionary_reserve: "整词保底", loanword_pair: "对应外来语",
    chinese_head: "完整拼音保留中文位置",
    short_kana: "单拍假名保底", same_language: "首选语言的后续候选",
    following_language: "其他语言的后续候选", japanese_han_tail: "纯拼音日语放在页尾",
    user_dictionary: "会话用户词",
    kana_fallback: "完整罗马字的假名兜底",
    japanese_variant_tail: "简化后与本页中文相同的日语表记放在页尾", raw_input: "原样字母",
  };
  data.candidates.forEach(({ text, source, annotation }, index) => {
    const reason = source === "Autocorrect" ? annotation : placement[ranking.placements?.[index]];
    if (reason) lines.push(`${index + 1}. ${text} · ${reason}`);
  });
  for (const { text, annotation } of data.lanes.zh) {
    if (annotation?.startsWith("模糊音 ")) lines.push(`${text} · ${annotation}`);
  }
  return lines.join("\n");
}

function renderView(view, snapshot) {
  displayed = view ? { view, snapshot } : null;
  const selected = view?.selected || "";
  const remaining = view?.remaining || "";
  if (selected) {
    keys.replaceChildren(element("span", selected, "selected-keys"), element("span", remaining));
  } else {
    keys.textContent = remaining;
  }
  keys.scrollLeft = keys.scrollWidth;
  const forced = view?.forced_language;
  byId("forced-language").textContent = forced ? `只看${fullLanguageNames[forced]}` : "自动";
  byId("punctuation-mode").textContent = view?.punctuation_mode === "always_fullwidth" ? "总是全角" : "跟随语言";
  candidateStatus.textContent = view?.composition_full ? "已到长度上限，请先选字"
    : view?.predicting ? "联想 · 按 1–9 选词，空格照常输入。"
    : remaining
    ? (view.candidates.length ? "" : "当前没有候选。可按回车上屏原样按键。")
    : "输入按键后查看候选。";
  renderCandidates(displayed);
  report.disabled = !remaining;
  byId("candidate-pages").hidden = !remaining;
  if (view) {
    const page = view.page;
    byId("previous-candidates").disabled = !page.has_previous;
    byId("next-candidates").disabled = !page.has_next;
    byId("candidate-page").textContent = `第 ${page.index + 1} 页 · ${page.has_next ? "还有下一页" : "没有下一页"}`;
    const dictionaryStatus = byId("dictionary-status");
    dictionaryStatus.textContent = `${view.dictionary.message}。`;
    dictionaryStatus.className = view.dictionary.effective === "fixtures" ? "dictionary-warning" : "muted";
    const auxiliaryStatus = byId("aux-status");
    auxiliaryStatus.textContent = view.auxiliary?.message ?? "";
    auxiliaryStatus.hidden = !auxiliaryStatus.textContent;
  }
}

function plainKey(modifiers) {
  return !(modifiers?.control || modifiers?.alt || modifiers?.command);
}

async function send(action, snapshot) {
  const view = await readJson(await fetch(`/api/session?${queryParams(snapshot)}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id: sessionId, predict_after_commit: snapshot.settings.predictAfterCommit, ...action }),
  }));
  if (action.action === "clear") committed.value = "";
  // This read-only host inserts printable keys that the IME passes through.
  const literal = !view.handled && action.action === "key" && printableKey.test(action.key) &&
    plainKey(action.modifiers) ? action.key : "";
  const inserted = view.commit || literal;
  if (inserted) {
    committed.value += inserted;
    committed.scrollTop = committed.scrollHeight;
  }
  byId("clear-committed").disabled = !committed.value;
  updateContext();
  renderView(view, {
    ...snapshot,
    keys: view.remaining,
    selected: view.selected,
    page: view.page.index + 1,
    settings: { ...snapshot.settings, force: view.forced_language || "" },
  });
  if (view.memory_status_changed || view.commit || isDeleteShortcut(action.key, action.modifiers)) {
    memoryDirty = true;
  }
}

function currentSnapshot(currentSettings, manual) {
  return { context: manual ?? committedContext(), settings: currentSettings };
}

function enqueue(action, page) {
  const currentSettings = settings();
  const manual = manualContext.checked ? manualText : null;
  const notice = byId("selection-error");
  activeQuery?.abort();
  pendingActions += 1;
  keyQueue = keyQueue.then(async () => {
    if (page && displayed !== page) return;
    notice.textContent = "";
    byId("feedback-notice").textContent = "";
    await send(action, currentSnapshot(currentSettings, manual));
  }).catch((error) => {
    sessionId = crypto.randomUUID();
    renderView(null);
    notice.textContent = `试打会话已重置。${error.message}`;
  }).finally(() => {
    pendingActions -= 1;
    if (pendingActions === 0) {
      queryDiagnostics();
      if (memoryDirty) return refreshMemory();
    }
  });
}

function isDeleteShortcut(key, modifiers) {
  return modifiers?.control && modifiers.shift && !modifiers.alt && !modifiers.command && /^[1-9]$/.test(key);
}

keys.addEventListener("keydown", (event) => {
  if (!options || event.isComposing) return;
  const modifiers = { shift: event.shiftKey, control: event.ctrlKey, alt: event.altKey,
    command: event.metaKey, repeat: event.repeat };
  let key = event.key;
  if (modifiers.control && modifiers.shift && !modifiers.alt && !modifiers.command) {
    const digit = /^Digit([1-9])$/.exec(event.code)?.[1];
    const shifted = "!@#$%^&*(".indexOf(key);
    key = digit || (key.length === 1 && shifted >= 0 ? String(shifted + 1) : key);
  }
  if (!(printableKey.test(key) || namedKeys.has(key))) return;
  const predicting = displayed?.view.predicting;
  const tabPassesThrough = key === "Tab" && !japanese.checked && !english.checked;
  if (tabPassesThrough && !predicting && !prediction.checked) return;
  const printable = printableKey.test(key);
  const hasComposition = !predicting && (displayed?.view.remaining || pendingActions);
  const browserNavigation = tabPassesThrough || modifiers.shift &&
    (key === "Tab" || key.startsWith("Arrow") || key === "PageUp" || key === "PageDown");
  const punctuationShortcut = !predicting && key === "." && modifiers.control &&
    !(modifiers.shift || modifiers.alt || modifiers.command);
  if (isDeleteShortcut(key, modifiers) && hasComposition || punctuationShortcut || plainKey(modifiers) &&
      (printable || predicting && key === "Escape" || hasComposition && !browserNavigation)) {
    event.preventDefault();
  }
  enqueue({ action: "key", key, modifiers });
});
keys.addEventListener("blur", () => {
  if (options) enqueue({ action: "interrupt" });
});

byId("clear-committed").addEventListener("click", () => {
  enqueue({ action: "clear" });
});
manualContext.addEventListener("change", () => {
  if (!options) return;
  updateContext();
  if (manualContext.checked) context.focus();
  enqueue({ action: "refresh" });
});
context.addEventListener("input", () => {
  if (!options) return;
  manualText = Array.from(context.value).slice(0, options.max_context).join("");
  if (context.value !== manualText) context.value = manualText;
  enqueue({ action: "refresh" });
});
for (const control of [scheme, dictionary, aux, showShapeCodes, autocorrect, prediction, japanese, english, fuzzy]) control.addEventListener("change", saveSettings);

function renderSnapshot(target, snapshot) {
  const current = snapshot.settings;
  const entries = [
    ["按键", snapshot.keys],
    ["上下文", snapshot.context || "（空）"],
    ["拼音方案", options?.schemes.find(({ id }) => id === current.scheme)?.name || current.scheme],
    ["模糊音", current.fuzzy.join("、") || "关闭"],
    ["辅助码", { radical: "部首（内置）", xiaohe: "小鹤形" }[current.aux_scheme] ?? "关"],
    ["自动纠错", current.autocorrect ? "开启" : "关闭"],
    ["语言", current.force ? `强制 ${languageNames[current.force]}` : "自动"],
    ["词典", (current.dict === "full" ? "完整词典" : "测试词典") +
      ({ fixtures: current.dict === "full" ? "（已回退到测试词典）" : "", none: "（不可用）" }[current.effective_dict] || "")],
    ["前 5 个候选", snapshot.candidates.map(({ text }) => text).join("、") || "（空）"],
  ];
  if (snapshot.expected !== undefined) entries.push(["期望结果", snapshot.expected], ["备注", snapshot.note || "（空）"]);
  target.replaceChildren(...entries.flatMap(([label, text]) => [element("dt", label), element("dd", text)]));
}

report.addEventListener("click", () => {
  if (!displayed) return;
  const { snapshot, view } = displayed;
  feedbackSnapshot = {
    ...snapshot,
    candidates: view.candidates.slice(0, 5).map(({ needs_kana_note, shape_note, ...candidate }) => candidate),
    settings: { ...snapshot.settings, effective_dict: view.dictionary.effective },
  };
  renderSnapshot(byId("snapshot"), feedbackSnapshot);
  byId("feedback-form").reset();
  byId("save-status").textContent = "";
  feedbackDialog.showModal();
});
byId("cancel-feedback").addEventListener("click", () => feedbackDialog.close());
feedbackDialog.addEventListener("cancel", (event) => {
  if (byId("save-feedback").disabled) event.preventDefault();
});
byId("feedback-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const save = byId("save-feedback");
  const cancel = byId("cancel-feedback");
  if (save.disabled) return;
  save.disabled = cancel.disabled = true;
  byId("save-status").textContent = "";
  try {
    await readJson(await fetch("/api/feedback", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...feedbackSnapshot, expected: byId("expected").value, note: byId("note").value }),
    }));
    feedbackDialog.close();
    byId("feedback-notice").textContent = "已保存反馈。";
  } catch (error) {
    byId("save-status").textContent = error.message;
  } finally {
    save.disabled = cancel.disabled = false;
  }
});

byId("show-feedback").addEventListener("click", async () => {
  const status = byId("history-status");
  const history = byId("history");
  status.textContent = "读取中…";
  history.replaceChildren();
  historyDialog.showModal();
  try {
    const response = await fetch("/api/feedback");
    if (!response.ok) await readJson(response);
    const lines = (await response.text()).split("\n").filter((line) => line.trim());
    const records = lines.map((line) => JSON.parse(line)).reverse();
    status.textContent = records.length ? `共 ${records.length} 条` : "暂无反馈。";
    for (const record of records) {
      const entry = element("details");
      const date = new Date(record.created_at_unix_ms).toLocaleString("zh-CN");
      const snapshot = element("dl", undefined, "snapshot");
      renderSnapshot(snapshot, record);
      entry.append(element("summary", `${record.keys} → ${record.expected} · ${date}`), snapshot);
      history.append(entry);
    }
  } catch (error) {
    status.textContent = `读取反馈失败。${error.message}`;
  }
});
byId("close-history").addEventListener("click", () => historyDialog.close());

const memoryKinds = { selection: "选词记录", pending_word: "造词待定", word: "用户词 · 已生效" };
const memoryReasons = ["", "找不到文件或目录", "没有权限或文件只读", "TSV 表头不受支持", "TSV 记录格式无效",
  "文件超过可导入的大小或条数", "请先关闭无痕模式", "文件路径无效", "等待文件锁超时", "磁盘空间不足",
  "文件正在使用", "记忆文件损坏或格式无效", "读写文件时出错"];
const memoryDate = new Intl.DateTimeFormat("zh-CN", { dateStyle: "short", timeStyle: "medium" });
// Counts decay over time; whole uses read better than "1.99 次".
const memoryCount = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 0 });
const memoryFraction = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 1 });
const formatMemoryCount = (count) => (count >= 1 ? memoryCount : memoryFraction).format(count);

function memoryReason(issue) {
  return memoryReasons[issue.code] || issue.message;
}

function renderMemory() {
  const status = memoryState?.status;
  const entries = memoryState?.entries || [];
  const incognito = byId("memory-incognito");
  incognito.checked = status?.incognito ?? false;
  incognito.disabled = !status || memoryBusy;
  const editsDisabled = incognito.disabled || incognito.checked;
  byId("memory-import").disabled = byId("memory-export").disabled = editsDisabled;
  byId("memory-clear").disabled = editsDisabled || !entries.length;
  const retry = byId("memory-retry");
  retry.hidden = !status?.last_error;
  retry.disabled = editsDisabled;
  if (status) {
    const label = byId("memory-status");
    label.className = status.last_error ? "error" : "muted";
    const failure = status.last_error;
    label.textContent = failure
      ? `学习记录未能保存或读取。${memoryReason(failure.issue)}（连续失败 ${failure.consecutive_failures} 次）`
      : `${status.file_attached ? "本机存盘已开启" : "仅保存在本次服务内存中"}${status.incognito ? " · 已暂停学习" : ""}`;
  }
  const filter = byId("memory-filter").value.trim().toLowerCase();
  const visible = entries.filter(({ keys, text }) => keys.toLowerCase().includes(filter) || text.toLowerCase().includes(filter));
  const empty = byId("memory-empty");
  empty.hidden = !status || visible.length > 0;
  empty.textContent = entries.length ? "没有符合筛选条件的记录。" : "暂无学习记录。";
  byId("memory-entries").replaceChildren(...visible.map((entry) => {
    const { kind, scheme, keys, text, count, last_used_unix } = entry;
    const row = element("li");
    const content = element("div");
    const name = options?.schemes.find(({ id }) => id === scheme)?.name || scheme;
    const date = new Date(last_used_unix * 1000);
    const time = Number.isFinite(date.valueOf()) ? memoryDate.format(date) : "时间超出显示范围";
    content.append(element("code", keys), " → ", element("strong", text),
      element("p", `${memoryKinds[kind]} · ${name} · ${formatMemoryCount(count)} 次 · ${time}`, "muted"));
    const remove = element("button", "删除", "quiet error");
    remove.type = "button";
    remove.title = `删除 ${keys} → ${text} 的学习记录`;
    remove.disabled = editsDisabled;
    remove.addEventListener("click", () => runMemoryOperation(async () => {
      const result = await changeMemory({ action: "delete", scheme, keys, text });
      return result.changed ? "已删除学习记录。" : "这条学习记录已不存在。";
    }, true));
    row.append(content, remove);
    return row;
  }));
}

async function refreshMemory() {
  memoryDirty = false;
  clearTimeout(memoryRetryTimer);
  const read = ++memoryRead;
  try {
    const result = await readJson(await fetch("/api/memory"));
    if (read !== memoryRead) return;
    memoryState = result;
    renderMemory();
    if (result.status.last_error && !result.status.incognito) {
      memoryRetryTimer = setTimeout(refreshMemory, 1000);
    }
  } catch (error) {
    if (read === memoryRead) byId("memory-status").textContent = `读取学习记录失败。${error.message}`;
  }
}

async function changeMemory(action) {
  const result = await readJson(await fetch("/api/memory", {
    method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(action),
  }));
  if (result.error) throw new Error(result.error);
  if (result.issue) throw new Error(memoryReason(result.issue));
  return result;
}

function runMemoryOperation(operation, refreshCandidates = false) {
  if (memoryBusy) return;
  const notice = byId("memory-notice");
  const currentSettings = settings();
  const manual = manualContext.checked ? manualText : null;
  memoryBusy = true;
  notice.hidden = true;
  renderMemory();
  keyQueue = keyQueue.then(async () => {
    try {
      notice.textContent = await operation();
      notice.className = "muted";
      if (refreshCandidates && displayed?.view.remaining) {
        activeQuery?.abort();
        await send({ action: "refresh" }, currentSnapshot(currentSettings, manual));
        if (pendingActions === 0) queryDiagnostics();
      }
    } catch (error) {
      notice.textContent = error.message;
      notice.className = "error";
    } finally {
      notice.hidden = !notice.textContent;
      memoryBusy = false;
      await refreshMemory();
    }
  });
}

byId("memory-filter").addEventListener("input", renderMemory);
byId("memory-incognito").addEventListener("change", (event) => {
  const enabled = event.target.checked;
  runMemoryOperation(async () => {
    await changeMemory({ action: "incognito", enabled });
    return "";
  });
});
byId("memory-clear").addEventListener("click", () => {
  if (confirm("清除全部试用台学习记录？")) runMemoryOperation(async () => {
    await changeMemory({ action: "clear" });
    return "已清除全部学习记录。";
  }, true);
});
byId("memory-retry").addEventListener("click", () => runMemoryOperation(async () => {
  await changeMemory({ action: "retry" });
  return "学习记录存盘已恢复。";
}, true));
byId("memory-import").addEventListener("click", () => byId("memory-file").click());
byId("memory-file").addEventListener("change", (event) => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  runMemoryOperation(async () => {
    const result = await readJson(await fetch("/api/memory/import", {
      method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: file,
    }));
    const counts = `新增 ${result.added} 条 · 合并 ${result.merged} 条 · 跳过 ${result.skipped} 条`;
    const first = result.first_issue;
    const details = first ? `\n首处错误在第 ${first.line} 行。${memoryReason(first)}（${first.message}）` : "";
    if (result.error) throw new Error(`导入失败。${memoryReason(result.error)}\n${counts}${details}`);
    return `导入完成。${counts}${details}`;
  }, true);
});
byId("memory-export").addEventListener("click", () => runMemoryOperation(async () => {
  const response = await fetch("/api/memory/export");
  if (!response.ok) await readJson(response);
  const url = URL.createObjectURL(await response.blob());
  const download = element("a");
  download.href = url;
  download.download = "playground-memory.tsv";
  download.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return "已下载学习记录。";
}));

async function start() {
  try {
    options = await readJson(await fetch("/api/schemes"));
    restoreSettings(options);
    updateContext();
    enqueue({ action: "refresh" });
  } catch (error) {
    candidateStatus.textContent = `无法加载试用台设置。${error.message}`;
  }
}

start();
