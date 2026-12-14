"use strict";

const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");
const { webcrypto } = require("node:crypto");
const { setImmediate: flush } = require("node:timers/promises");
const vm = require("node:vm");

const source = readFileSync(join(__dirname, "../web/app.js"), "utf8");

function element(tag, id) {
  const events = new Map();
  let text = "";
  const node = {
    events, value: "", checked: id === "autocorrect",
    get textContent() { return text + node.children.map((child) => child.textContent ?? child).join(""); },
    set textContent(value) { text = value; node.children = []; },
    addEventListener: (type, handler) => events.set(type, handler),
    children: [],
    append(...children) { node.children.push(...children); },
    replaceChildren(...children) {
      text = "";
      node.children = children;
      if (id === "scheme") node.value = children[0]?.value;
    },
    focus() {},
    click() { events.get("click")?.({ target: node }); },
    querySelectorAll: () => node.children.map((label) => label.children[0]).filter((input) => input.checked),
    reset() {},
    showModal() { node.open = true; },
    close() { node.open = false; },
  };
  return node;
}

async function playground(t, previous = { version: 2, dict: "fixtures" }) {
  const base = process.env.FUSION_PLAYGROUND_TEST_URL;
  assert.ok(base, "Start the keyboard tests through the playground's browser_keyboard integration test");

  const elements = new Map();
  const get = (id) => {
    if (!elements.has(id)) elements.set(id, element(undefined, id));
    return elements.get(id);
  };
  const requests = [];
  const inFlight = new Set();
  const gates = [];
  let stored = previous;
  let confirmClear = false;
  const runtime = vm.createContext({
    AbortController, URL, URLSearchParams, crypto: webcrypto, setTimeout, clearTimeout,
    confirm: () => confirmClear,
    document: { getElementById: get, createElement: element },
    Option: function (label, value) { this.textContent = label; this.value = value; },
    localStorage: {
      getItem: () => JSON.stringify(stored),
      setItem: (_key, value) => { stored = JSON.parse(value); },
    },
    fetch(url, options) {
      const target = new URL(url, base);
      const entry = { path: target.pathname, params: target.searchParams,
        body: options?.headers?.["Content-Type"] === "application/json" ? JSON.parse(options.body) : options?.body,
        signal: options?.signal };
      const gateIndex = gates.findIndex(({ match }) => match(entry));
      const [gate] = gateIndex < 0 ? [] : gates.splice(gateIndex, 1);
      requests.push(entry);
      const reply = (async () => {
        const response = await fetch(target, gate ? { ...options, signal: undefined } : options);
        const body = await response.text();
        gate?.started.resolve();
        if (gate) await gate.release.promise;
        return { ok: response.ok, json: async () => JSON.parse(body), text: async () => body };
      })();
      inFlight.add(reply);
      reply.then(() => inFlight.delete(reply), () => inFlight.delete(reply));
      return reply;
    },
  });
  await vm.runInContext(source, runtime);
  const waitActions = () => vm.runInContext("keyQueue", runtime);
  const settle = async () => {
    await waitActions();
    await Promise.allSettled([...inFlight]);
    await flush();
    assert.equal(get("selection-error").textContent, "");
  };
  await settle();
  return {
    get, requests, base, settle, waitActions,
    hold(match) {
      const gate = { match, started: Promise.withResolvers(), release: Promise.withResolvers() };
      gates.push(gate);
      t.after(() => gate.release.resolve());
      return { started: gate.started.promise, release: gate.release.resolve };
    },
    key(key, modifiers = {}) {
      let prevented = false;
      get("keys").events.get("keydown")({
        key, ...modifiers, preventDefault: () => { prevented = true; },
      });
      return prevented;
    },
    enter(keys) {
      for (const key of keys) assert.ok(this.key(key), `handled key ${JSON.stringify(key)}`);
    },
    async type(keys) {
      this.enter(keys);
      await settle();
    },
    clickCandidate(text) {
      const candidate = this.candidateRows.find(({ children }) => children[1].textContent === text);
      assert.ok(candidate, `${text} missing from ${this.candidateRows.map((row) => row.textContent)}`);
      candidate.events.get("click")();
    },
    set(id, property, value, event = "change") {
      get(id)[property] = value;
      get(id).events.get(event)({ target: get(id) });
    },
    confirmClear(value) { confirmClear = value; },
    get composing() { return get("keys").textContent; },
    get committed() { return get("committed").value; },
    get ranking() { return get("ranking").textContent; },
    get candidateRows() { return get("candidates").children.map(({ children }) => children[0]); },
    get memoryRows() { return get("memory-entries").children; },
    get languageMode() { return get("forced-language").textContent; },
    get pageLabel() { return get("candidate-page").textContent; },
    get stored() { return stored; },
  };
}

test("saved settings migrate and corrections stay visible in the ranking explanation", async (t) => {
  const page = await playground(t, { dict: "fixtures" });
  assert.equal(page.stored.dict, "full");
  assert.equal(page.stored.version, 2);
  assert.equal(page.stored.autocorrect, true);
  await page.type("zhognguo");
  assert.match(page.ranking, /纠错 zhogn → zhong/u);
  assert.equal(page.candidateRows[0].textContent, "1中国");
  page.set("autocorrect", "checked", false);
  await page.settle();
  assert.equal(page.stored.autocorrect, false);
  assert.equal(page.composing, "zhognguo");
  assert.doesNotMatch(page.candidateRows[0].textContent, /中国/u);
  const reloaded = await playground(t, { ...page.stored, dict: "fixtures" });
  assert.equal(reloaded.stored.dict, "fixtures");
  assert.equal(reloaded.stored.autocorrect, false);
});

test("the auxiliary selector preserves old settings and shows the Xiaohe fallback", async (t) => {
  const page = await playground(t, { version: 2, dict: "fixtures", scheme: "xiaohe", aux: true });
  assert.equal(page.get("aux").value, "radical");
  assert.equal(page.get("show-shape-codes").checked, false);
  await page.type("ycj");
  assert.equal(page.candidateRows[0].textContent, "1钥");
  assert.equal(page.get("aux-status").hidden, true);
  page.set("show-shape-codes", "checked", true);
  await page.settle();
  assert.equal(page.stored.show_shape_codes, true);
  assert.equal(page.candidateRows[0].textContent, "1钥j");
  page.set("aux", "value", "xiaohe");
  await page.settle();
  assert.equal(page.stored.aux_scheme, "xiaohe");
  assert.equal(page.candidateRows[0].textContent, "1钥j");
  assert.equal(page.get("aux-status").hidden, false);
  assert.match(page.get("aux-status").textContent, /暂用部首/u);
  const reloaded = await playground(t, page.stored);
  assert.equal(reloaded.get("aux").value, "xiaohe");
  assert.equal(reloaded.get("show-shape-codes").checked, true);
  await reloaded.type("yc");
  reloaded.set("aux", "value", "off");
  await reloaded.settle();
  assert.equal(reloaded.stored.aux, false);
  assert.equal(reloaded.get("show-shape-codes").disabled, true);
  assert.equal(reloaded.candidateRows.find((row) => row.children[1].textContent === "钥").children.length, 2);
  assert.equal(reloaded.get("aux-status").hidden, true);
});

test("consecutive commits teach a word, the delete shortcut updates both views and incognito pauses learning", async (t) => {
  const page = await playground(t);
  page.confirmClear(true);
  page.get("memory-clear").click();
  await page.settle();
  const pair = async () => {
    for (const [keys, text] of [["ronghe", "融合"], ["shurufa", "输入法"]]) {
      await page.type(keys);
      page.clickCandidate(text);
      await page.settle();
    }
  };
  const learnedWord = () => page.memoryRows.find((row) => row.textContent.includes("rongheshurufa → 融合输入法"));
  await pair();
  assert.match(learnedWord().textContent, /造词待定.*1 次/);
  await pair();
  assert.equal(page.committed, "融合输入法融合输入法");
  assert.match(learnedWord().textContent, /已生效.*2 次/);
  assert.ok(page.memoryRows.some((row) => /ronghe → 融合.*2 次/.test(row.textContent)));

  page.set("memory-filter", "value", "融合输入法", "input");
  assert.ok(learnedWord());
  assert.ok(page.memoryRows.every((row) => row.textContent.includes("融合输入法")));
  page.set("memory-filter", "value", "rongheshurufa", "input");
  assert.ok(learnedWord());
  assert.ok(page.memoryRows.every((row) => row.children[0].children[0].textContent.includes("rongheshurufa")));

  const candidates = () => page.candidateRows.map((row) => row.children[1].textContent);
  await page.type("rongheshurufa");
  const position = candidates().indexOf("融合输入法");
  assert.ok(position >= 0 && position < 3, candidates().join("、"));
  const previousCandidate = page.candidateRows[position];
  assert.ok(page.key("!@#"[position], { code: `Digit${position + 1}`, ctrlKey: true, shiftKey: true }));
  await page.settle();
  assert.ok(!learnedWord());
  // The fixture can also compose this phrase without the learned entry.
  assert.ok(!page.candidateRows.includes(previousCandidate));
  assert.equal(page.composing, "rongheshurufa");

  page.set("memory-filter", "value", "", "input");
  const previousRows = page.memoryRows.map((row) => row.textContent);
  await page.type(["Escape"]);
  page.set("memory-incognito", "checked", true);
  page.enter("ronghe");
  await page.settle();
  page.clickCandidate("融合");
  await page.settle();
  await page.type("shurufa");
  page.clickCandidate("输入法");
  await page.settle();
  assert.equal(page.committed, "融合输入法融合输入法融合输入法");
  assert.deepEqual(page.memoryRows.map((row) => row.textContent), previousRows);
  assert.equal(page.get("memory-import").disabled, true);
  page.set("memory-incognito", "checked", false);
  await page.settle();
});

test("the memory panel shows import results, deletes rows and confirms clearing", async (t) => {
  const page = await playground(t);
  const record = '# fusion-ime-memory-tsv\t1\nkind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\n' +
    'word\t"quanpin"\t"shiyongtai"\t"彗星试用台"\t"shi yong tai"\t2\t1800000000\t"zh"\t\t\ninvalid row\n';
  page.set("memory-file", "files", [new Blob([record])]);
  await page.settle();
  assert.match(page.get("memory-notice").textContent, /新增 1 条 · 合并 0 条 · 跳过 1 条/);
  assert.match(page.get("memory-notice").textContent, /第 4 行/);
  page.set("memory-filter", "value", "shiyongtai", "input");
  assert.equal(page.memoryRows.length, 1);
  await page.type("shiyongtai");
  const learned = () => page.candidateRows.findIndex((row) => row.children[1].textContent === "彗星试用台");
  const position = learned();
  assert.ok(position >= 0 && position < 3);
  assert.ok(page.key("!@#"[position], { ctrlKey: true, shiftKey: true }));
  await page.settle();
  assert.equal(learned(), -1);
  assert.equal(page.memoryRows.length, 0);

  page.set("memory-file", "files", [new Blob([record])]);
  await page.settle();
  assert.ok(learned() >= 0);
  page.memoryRows[0].children[1].click();
  await page.settle();
  assert.equal(page.memoryRows.length, 0);
  assert.equal(learned(), -1);

  page.set("memory-filter", "value", "", "input");
  assert.ok(page.memoryRows.length > 0);
  page.get("memory-clear").click();
  await page.settle();
  assert.ok(page.memoryRows.length > 0);
  page.confirmClear(true);
  page.get("memory-clear").click();
  await page.settle();
  assert.equal(page.memoryRows.length, 0);
});

test("after-commit predictions are optional and use digits while Space stays literal", async (t) => {
  const page = await playground(t);
  assert.equal(page.get("predict-after-commit").checked, false);
  await page.type("zhongguo");
  await page.type([" "]);
  assert.equal(page.committed, "中国");
  assert.deepEqual(page.candidateRows, []);

  page.set("predict-after-commit", "checked", true);
  await page.settle();
  assert.equal(page.stored.predictAfterCommit, true);
  await page.type("zhongguo");
  assert.equal(page.requests.at(-1).path, "/api/query");
  assert.equal(page.requests.at(-1).params.has("predictAfterCommit"), false);
  await page.type([" "]);
  assert.equal(page.composing, "");
  assert.equal(page.committed, "中国中国");
  assert.equal(page.candidateRows[0].textContent, "1人民");
  assert.match(page.get("candidate-status").textContent, /联想/u);
  assert.equal(page.get("candidate-pages").hidden, true);

  await page.type("1");
  assert.equal(page.committed, "中国中国人民");
  assert.equal(page.candidateRows[0].textContent, "1生活");
  await page.type([" "]);
  assert.equal(page.committed, "中国中国人民 ");
  assert.deepEqual(page.candidateRows, []);

  await page.type([..."zhongguo", " "]);
  assert.equal(page.key("Tab"), false);
  await page.settle();
  assert.deepEqual(page.candidateRows, []);
  await page.type([..."zhongguo", " "]);
  page.get("keys").events.get("blur")();
  await page.settle();
  assert.deepEqual(page.candidateRows, []);
  assert.equal(page.committed, "中国中国人民 中国中国");
});

test("partial selection renders the selected prefix and supports undo, Enter, Escape and settings refresh", async (t) => {
  for (const [keys, scheme] of [["xnhe", "xiaohe"], ["xiaohe", "quanpin"]]) {
    const page = await playground(t, { version: 2, dict: "fixtures", scheme });
    const selectSmall = async () => {
      page.clickCandidate("小");
      await page.settle();
      assert.equal(page.composing, "小he");
      assert.equal(page.get("keys").children[0].className, "selected-keys");
      assert.equal(page.requests.at(-1).params.get("selected"), "小");
    };
    await page.type(keys);
    await selectSmall();
    await page.type(["a", "Backspace"]);
    assert.equal(page.composing, "小he");
    await page.type(["Backspace"]);
    assert.equal(page.composing, keys);
    await selectSmall();
    await page.type(["Enter"]);
    assert.equal(page.committed, "小he");
    await page.type(keys);
    await selectSmall();
    await page.type(["Escape"]);
    assert.equal(page.composing, "");
    assert.equal(page.committed, "小he");
    await page.type(keys);
    await selectSmall();
    page.set("scheme", "value", scheme === "xiaohe" ? "quanpin" : "xiaohe");
    await page.settle();
    assert.equal(page.requests.at(-1).params.get("selected"), "");
    assert.equal(page.composing, keys);
    page.set("scheme", "value", scheme);
    await page.settle();
    await selectSmall();
    page.clickCandidate("和");
    await page.settle();
    assert.equal(page.composing, "");
    assert.equal(page.committed, "小he小和");
  }
});

test("composition limit warns without leaking keys or committing", async (t) => {
  const page = await playground(t);
  const status = () => page.get("candidate-status").textContent;
  await page.type("a".repeat(127));
  assert.doesNotMatch(status(), /长度上限/u);
  await page.type("ab");
  assert.equal(page.composing, "a".repeat(128));
  assert.equal(page.committed, "");
  assert.equal(status(), "已到长度上限，请先选字");
  assert.ok(page.key("Backspace"));
  await page.settle();
  assert.equal(page.composing.length, 127);
  assert.doesNotMatch(status(), /长度上限/u);
  await page.type("a");
  assert.ok(page.key("Enter"));
  await page.settle();
  assert.equal(page.composing, "");
  assert.equal(page.committed, "a".repeat(128));
  assert.doesNotMatch(status(), /长度上限/u);
});

test("arrows, page keys, aliases and buttons page through the server view", async (t) => {
  const page = await playground(t);
  await page.type("xian");
  const first = page.candidateRows[0].textContent;
  await page.type(["ArrowLeft", "ArrowRight"]);
  const second = page.candidateRows[0].textContent;
  assert.notEqual(first, second);
  assert.match(page.pageLabel, /第 2 页/u);
  await page.type(["PageUp", "="]);
  assert.equal(page.candidateRows[0].textContent, second);
  await page.type("-");
  assert.equal(page.candidateRows[0].textContent, first);
  page.get("next-candidates").events.get("click")();
  await page.settle();
  assert.equal(page.candidateRows[0].textContent, second);
  // Page 2 can start with a prefix such as 夏; Enter then commits it with the raw remaining keys.
  await page.type(["ArrowLeft", "PageDown", "1", "Enter"]);
  assert.ok(page.committed.startsWith(second.slice(1)), page.committed);
  assert.equal(page.composing, "");
  assert.equal(page.key("Tab"), false);
  await page.settle();
});

test("Shift with period or comma pages without committing the composition", async (t) => {
  const page = await playground(t);
  await page.type("xian");
  const first = page.candidateRows[0].textContent;
  assert.ok(page.key(">", { code: "Period", shiftKey: true }));
  await page.settle();
  assert.match(page.pageLabel, /第 2 页/u);
  assert.notEqual(page.candidateRows[0].textContent, first);
  assert.ok(page.key("<", { code: "Comma", shiftKey: true }));
  assert.ok(page.key("<", { code: "Comma", shiftKey: true }));
  await page.settle();
  assert.match(page.pageLabel, /第 1 页/u);
  assert.equal(page.candidateRows[0].textContent, first);
  assert.equal(page.composing, "xian");
  assert.equal(page.committed, "");
});

test("Tab starts in Chinese and Space selects from the next language", async (t) => {
  const page = await playground(t);
  await page.type("made");
  await page.type(["Tab"]);
  assert.equal(page.languageMode, "只看中文");
  await page.type(["Tab"]);
  assert.equal(page.languageMode, "只看日语");
  assert.match(page.pageLabel, /第 1 页/u);
  await page.type([" ", ..."ABC", "Enter", ..."ku"]);
  assert.equal(page.committed, "までABC");
  assert.equal(page.composing, "ku");
  assert.equal(page.languageMode, "自动");
});

test("language switches refresh the session and diagnostics and leave Tab to the browser in Chinese only", async (t) => {
  const page = await playground(t, { version: 2, dict: "fixtures", japanese: false });
  await page.type("tsunami");
  const lastRequest = (path) => page.requests.findLast((request) => request.path === path);
  for (const path of ["/api/session", "/api/query"]) {
    const { params } = lastRequest(path);
    assert.equal(params.get("japanese"), "0");
    assert.equal(params.get("english"), "1");
  }
  assert.ok(page.candidateRows.every(({ children }) => children[1].lang !== "ja"));
  for (let i = 0; i < 3; i += 1) {
    await page.type(["Tab"]);
    assert.notEqual(page.languageMode, "只看日语");
  }
  page.set("japanese", "checked", true);
  await page.type(["Escape", ..."tsunami"]);
  assert.ok(page.candidateRows.some(({ children }) => children[1].textContent === "津波"));
  page.set("japanese", "checked", false);
  await page.settle();
  assert.equal(page.composing, "tsunami");
  assert.ok(page.candidateRows.every(({ children }) => children[1].lang !== "ja"));
  await page.type(["Escape", "s"]);
  assert.ok(page.candidateRows.some(({ children }) => children[1].textContent === "是"));
  await page.type(["Tab"]);
  assert.equal(page.languageMode, "只看中文");
  await page.type(["Tab"]);
  assert.equal(page.languageMode, "只看英文");
  page.set("english", "checked", false);
  await page.settle();
  assert.equal(page.stored.japanese, false);
  assert.equal(page.stored.english, false);
  assert.equal(lastRequest("/api/session").body.action, "refresh");
  assert.equal(lastRequest("/api/session").params.get("english"), "0");
  assert.equal(lastRequest("/api/query").params.get("force"), "");
  assert.equal(page.languageMode, "自动");
  assert.equal(page.key("Tab"), false);
});

test("candidate rows show kana, original loanwords and localized origins", async (t) => {
  const page = await playground(t);
  await page.type("nakano");
  for (let i = 0; i < 2 && !page.candidateRows.some(({ textContent }) => textContent.includes("中野")); i += 1) {
    await page.type(["Tab"]);
  }
  const kanji = page.candidateRows.find(({ children }) => children[1].textContent === "中野");
  assert.deepEqual(kanji.children.slice(1).map(({ textContent, lang }) => [textContent, lang]),
    [["中野", "ja"], ["なかの", "ja"]]);
  assert.match(kanji.title, /日语 · 词典/u);
  await page.type(["Escape", ..."zhongguo"]);
  const merged = page.candidateRows.find(({ children }) => children[1].textContent === "中国");
  assert.equal(merged.children[1].lang, "zh-CN");
  assert.match(merged.title, /中文 · 词典\n日语 · 普通话读音/u);
  await page.type(["Escape", ..."arubaito"]);
  const loan = page.candidateRows.find(({ children }) => children[1].textContent === "アルバイト");
  assert.match(loan.children[2].textContent, /Arbeit/u);
});

test("rapid women + Space + tsunami waits for each key and ignores late diagnostics", async (t) => {
  const page = await playground(t);
  const diagnostic = page.hold(({ path, params }) => path === "/api/query" && params.get("keys") === "wome");
  page.enter("wome");
  await diagnostic.started;

  const lastKey = page.hold(({ path, body }) => path === "/api/session" && body.key === "n");
  page.enter("n tsunami");
  await lastKey.started;
  assert.equal(page.composing, "wome");
  assert.equal(page.committed, "");
  assert.equal(page.requests.at(-1).body.key, "n");
  lastKey.release();
  await page.waitActions();
  assert.equal(page.committed, "我们");
  assert.equal(page.composing, "tsunami");
  const start = page.requests.find(({ body }) => body?.key === "t");
  assert.equal(start.params.get("context"), "我们");
  assert.equal(page.requests.find(({ params }) => params.get("keys") === "wome").signal.aborted, true);
  diagnostic.release();
  await page.settle();
  assert.equal(page.composing, "tsunami");
  assert.ok(page.candidateRows.some(({ textContent }) => textContent.includes("津波")));
});

test("punctuation follows the committed Chinese, Japanese and English text", async (t) => {
  const page = await playground(t);
  for (const [keys, word, mark] of [
    ["women", "我们", "，"], ["taberu", "食べる", "，"], ["thank", "thank", ","],
  ]) {
    await page.type(keys);
    page.clickCandidate(word);
    await page.type(",");
    assert.equal(page.committed, word + mark);
    page.get("clear-committed").events.get("click")();
    await page.settle();
    assert.equal(page.committed, "");
  }
});

test("decimals, paired quotes, verbatim URLs and Ctrl+period use the session", async (t) => {
  const page = await playground(t);
  await page.type("3.14");
  assert.equal(page.committed, "3。14");
  await page.type([..."women", " ", '"', "!", '"']);
  assert.equal(page.committed, "3。14我们“！”");
  await page.type("www.");
  assert.equal(page.composing, "www.");
  assert.equal(page.candidateRows[0].textContent, "1www.");
  await page.type(["Enter"]);
  assert.equal(page.committed, "3。14我们“！”www.");
  await page.type([..."thank", " "]);
  assert.equal(page.key(".", { ctrlKey: true }), true);
  assert.equal(page.key(".", { ctrlKey: true, repeat: true }), true);
  await page.type(",3.14");
  assert.equal(page.get("punctuation-mode").textContent, "总是全角");
  assert.match(page.committed, /thank，3。14$/u);
  await page.type("?");
  assert.equal(page.key(".", { ctrlKey: true }), true);
  await page.type([..."thank", " "]);
  await page.type(",");
  assert.equal(page.get("punctuation-mode").textContent, "跟随语言");
  assert.match(page.committed, /thank,$/u);
});

test("an English commit inserts a space at the start of the next English word", async (t) => {
  const page = await playground(t);
  await page.type([..."thank", " "]);
  assert.equal(page.committed, "thank");
  await page.type("you");
  for (let i = 0; i < 3 && !page.candidateRows.some(({ children }) => children[1].textContent === "you"); i += 1) {
    await page.type(["Tab"]);
  }
  page.clickCandidate("you");
  await page.settle();
  assert.equal(page.committed, "thank you");
});

test("fuzzy readings and manual context reach diagnostics and the feedback snapshot", async (t) => {
  const page = await playground(t);
  const fuzzy = page.get("fuzzy").children.find(({ children }) => children[0].value === "z-zh");
  fuzzy.children[0].checked = true;
  page.get("fuzzy").events.get("change")();
  await page.type("zongguo");
  assert.match(page.ranking, /中国 · 模糊音 z\/zh/u);
  page.set("manual-context", "checked", true);
  page.set("context", "value", "これは", "input");
  await page.type(["Escape", ..."made"]);
  assert.equal(page.candidateRows[0].textContent, "1まで");
  assert.match(page.ranking, /前文 日/u);
  page.get("report").events.get("click")();
  assert.equal(page.get("feedback-dialog").open, true);
  page.get("expected").value = "まで";
  page.get("note").value = "键盘集成测试";
  await page.get("feedback-form").events.get("submit")({ preventDefault() {} });
  const response = await fetch(new URL("/api/feedback", page.base));
  const saved = JSON.parse(await response.text());
  assert.equal(saved.keys, "made");
  assert.equal(saved.context, "これは");
  assert.equal(saved.candidates[0].text, "まで");
  assert.equal(saved.settings.effective_dict, "fixtures");
  assert.equal(page.get("feedback-notice").textContent, "已保存反馈。");
});
