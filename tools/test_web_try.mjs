import assert from "node:assert/strict";
import { createHash, webcrypto } from "node:crypto";
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { gunzipSync } from "node:zlib";

const directory = process.argv[2];
if (!directory) throw new Error("Usage: node tools/test_web_try.mjs WEB_TRY_DIR [BUILT_WASM]");
if (!existsSync(join(directory, "manifest.json"))) {
  console.log("Skipping web end-to-end test: no generated manifest in " + directory);
  process.exit(0);
}

const moduleURL = new URL("../website/fusion-web.js", import.meta.url);
const source = await readFile(moduleURL);
// Load the browser ES module without package.json or npm.
const { FusionWeb } = await import("data:text/javascript;base64," + source.toString("base64"));
const cases = JSON.parse(await readFile(new URL("../engine/fusion-web/tests/quality.json", import.meta.url)));
const manifest = JSON.parse(await readFile(join(directory, "manifest.json")));
assert.equal(manifest.version, 2, "rebuild the web trial assets with build_web_try.py");
assert.equal(manifest.notices, "third-party-notices.txt");

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const assets = new Map();
for (const entry of [manifest.wasm, ...manifest.dictionaries, ...manifest.attachments]) {
  const bytes = await readFile(join(directory, entry.file));
  assert.equal(bytes.byteLength, entry.bytes);
  assert.equal(sha256(bytes), entry.sha256);
  assets.set(entry.file, bytes);
  if (entry.gzip_bytes !== undefined) {
    const name = entry.file + ".gz";
    const compressed = await readFile(join(directory, name));
    assert.equal(compressed.byteLength, entry.gzip_bytes);
    assert.equal(sha256(compressed), entry.gzip_sha256);
    assert.deepEqual(gunzipSync(compressed), bytes);
    assets.set(name, compressed);
  }
}
for (const dict of manifest.dictionaries) {
  assert.ok(dict.entries > 0 && dict.sources.length > 0, dict.file);
}
assert.ok(assets.has(manifest.notices));
if (manifest.attribution) assert.ok(assets.has(manifest.attribution));

globalThis.location = new URL("https://fusion.test/project/index.html");
const Decompress = globalThis.DecompressionStream;
assert.equal(typeof Decompress, "function", "Node must provide DecompressionStream");
Object.defineProperty(globalThis, "crypto", { configurable: true, value: webcrypto });

function mockFetch(trialManifest = manifest, overrides = new Map()) {
  const stats = { names: [], active: 0, peak: 0 };
  globalThis.fetch = async (url, options) => {
    assert.equal(url.origin, location.origin);
    assert.equal(options.mode, "same-origin");
    assert.equal(options.redirect, "error");
    const name = url.pathname.split("/").at(-1);
    assert.equal(url.pathname, "/project/try/" + name);
    stats.names.push(name);
    if (name === "manifest.json") return Response.json(trialManifest);
    const bytes = overrides.get(name) ?? assets.get(name);
    assert.ok(bytes, name);
    stats.active++;
    stats.peak = Math.max(stats.peak, stats.active);
    let offset = 0;
    let closed = false;
    const finish = () => {
      if (!closed) stats.active--;
      closed = true;
    };
    return new Response(new ReadableStream({
      async pull(controller) {
        await new Promise(setImmediate);
        if (closed) return;
        if (options.signal.aborted) {
          finish();
          throw options.signal.reason;
        }
        if (offset === bytes.length) {
          finish();
          controller.close();
          return;
        }
        const chunk = bytes.subarray(offset, offset + 128 * 1024);
        offset += chunk.length;
        controller.enqueue(chunk);
      },
      cancel: finish,
    }));
  };
  return stats;
}

const instantiate = WebAssembly.instantiate;
let memory;
WebAssembly.instantiate = async (...args) => {
  const result = await instantiate(...args);
  memory = result.instance.exports.memory;
  return result;
};

function exercise(ime) {
  function type(keys) {
    let view;
    for (const key of keys) view = ime.key(key);
    return view;
  }

  for (const { scheme, keys, first4, first, contains } of cases) {
    ime.clear();
    ime.setScheme(scheme);
    const view = type(keys);
    assert.equal(view.page, 1, keys);
    assert.equal(view.remaining, keys, keys);
    const words = view.candidates.map((candidate) => candidate.text);
    if (first4) assert.deepEqual(words.slice(0, 4), first4, keys);
    if (first) assert.equal(words[0], first, keys);
    if (contains) assert.ok(words.includes(contains), keys);
  }

  ime.clear();
  ime.setScheme("quanpin");
  assert.equal(type("xiaoku").composition, "xiao ku");
  assert.equal(ime.key("=").page, 2);
  assert.equal(ime.key("-").page, 1);
  assert.equal(ime.key("PageDown").hasPrevious, true);
  assert.equal(ime.page(-1).hasPrevious, false);
  assert.ok(ime.key("Tab").forcedLanguage);
  assert.equal(ime.key("Backspace").remaining, "xiaok");
  assert.equal(ime.key("Escape").composition, "");
  const loan = type("arubaito").candidates[0];
  assert.equal(loan.note, "〔德〕Arbeit");
  assert.equal(loan.noteKind, "loanword");
  assert.equal(ime.select(1).commit, loan.text);
  assert.equal(ime.setContext("今朝の").commit, "");
  const tsunami = type("tsunami").candidates[0];
  assert.equal(tsunami.note, "つなみ");
  assert.equal(tsunami.noteKind, "kana");
  assert.equal(ime.key("1").commit, tsunami.text);
  type("Hello");
  assert.equal(ime.key("Enter").commit, "Hello");
  ime.setScheme("weiruan");
  ime.setContext("");
  const ming = type("m;");
  assert.equal(ming.reading, "ming");
  assert.equal(ming.candidates[0].language, "zh");
  assert.equal(ime.key(" ").commit, ming.candidates[0].text);
  assert.throws(() => ime.select(0), /index/);

  // Exercise the complete JS call (including UTF-8 and JSON) after warm-up.
  const samples = [];
  for (let repeat = 0; repeat < 10; repeat++) {
    for (const { scheme, keys } of cases) {
      ime.clear();
      ime.setContext("");
      ime.setScheme(scheme);
      for (const key of keys) {
        const start = performance.now();
        ime.key(key);
        samples.push(performance.now() - start);
      }
    }
  }
  samples.sort((a, b) => a - b);
  const middle = Math.floor(samples.length / 2);
  const median = (samples[middle] + samples[Math.floor((samples.length - 1) / 2)]) / 2;
  return { samples: samples.length, median, max: samples.at(-1) };
}

async function checkPath(gzip, trialManifest = manifest, overrides) {
  globalThis.DecompressionStream = gzip ? Decompress : undefined;
  const stats = mockFetch(trialManifest, overrides);
  const expected = new Map(trialManifest.dictionaries.map((entry) =>
    [entry.file, gzip ? entry.gzip_bytes : entry.bytes]));
  const total = [...expected.values()].reduce((sum, value) => sum + value, 0);
  const actual = new Map();
  let downloaded = 0;
  let progressEvents = 0;
  const start = performance.now();
  const ime = await FusionWeb.load({
    base: "try/",
    onProgress({ loadedBytes, totalBytes, file }) {
      assert.equal(totalBytes, total);
      if (progressEvents === 0) {
        assert.deepEqual({ loadedBytes, file }, { loadedBytes: 0, file: null });
      } else {
        assert.ok(expected.has(file));
        assert.ok(loadedBytes > downloaded && loadedBytes <= total);
        actual.set(file, (actual.get(file) ?? 0) + loadedBytes - downloaded);
      }
      downloaded = loadedBytes;
      progressEvents++;
    },
  });
  const loadTime = performance.now() - start;
  assert.equal(downloaded, total);
  assert.deepEqual(actual, expected);
  assert.ok(progressEvents > expected.size + 1);
  assert.equal(stats.peak, 4);
  assert.equal(stats.active, 0);
  const requested = [trialManifest.wasm, ...trialManifest.dictionaries].map(({ file }) =>
    gzip ? file + ".gz" : file);
  assert.deepEqual(stats.names, ["manifest.json", ...requested]);
  const loadedMemory = memory.buffer.byteLength;
  const { samples, median, max } = exercise(ime);
  assert.equal(stats.names.length, expected.size + 2, "no requests while typing");
  const route = gzip ? "gzip" : overrides ? "fresh Wasm, raw" : "raw";
  console.log(`Web end-to-end (${route}): ${cases.length} quality cases; ${downloaded} dictionary bytes; ` +
    `load ${loadTime.toFixed(1)} ms; ${samples} key timings, median ${median.toFixed(3)} ms, ` +
    `max ${max.toFixed(3)} ms; Wasm linear memory after loading: ${loadedMemory} bytes`);
}

await assert.rejects(FusionWeb.load({ base: "https://elsewhere.test/try/" }), /same-origin/);
await checkPath(true);
await checkPath(false);

// --check may build a fresh Wasm that differs from the assets supplied for this run.
if (process.argv[3]) {
  const fresh = await readFile(process.argv[3]);
  if (!fresh.equals(assets.get(manifest.wasm.file))) {
    const current = structuredClone(manifest);
    Object.assign(current.wasm, { bytes: fresh.length, sha256: sha256(fresh) });
    await checkPath(false, current, new Map([[current.wasm.file, fresh]]));
  }
}

const legacy = mockFetch({ ...manifest, version: 1 });
await assert.rejects(FusionWeb.load(), /Unsupported Fusion IME manifest version/);
assert.deepEqual(legacy.names, ["manifest.json"]);

const first = manifest.dictionaries[0];
const badDictionary = structuredClone(manifest);
badDictionary.dictionaries[0].sha256 = "0".repeat(64);
const badWasm = { ...manifest, wasm: { ...manifest.wasm, sha256: "0".repeat(64) } };
for (const gzip of [true, false]) {
  globalThis.DecompressionStream = gzip ? Decompress : undefined;
  mockFetch(badDictionary);
  await assert.rejects(FusionWeb.load(), { message: "SHA-256 mismatch for " + first.file });
  mockFetch(badWasm);
  await assert.rejects(FusionWeb.load(), { message: "SHA-256 mismatch for " + manifest.wasm.file });
}

globalThis.DecompressionStream = Decompress;
Object.defineProperty(globalThis, "crypto", { value: undefined });
mockFetch(badDictionary);
await FusionWeb.load();
const badLength = structuredClone(manifest);
badLength.dictionaries[0].bytes++;
badLength.dictionary_bytes++;
mockFetch(badLength);
await assert.rejects(FusionWeb.load(), { message: "Size mismatch for " + first.file });

const gzipName = first.file + ".gz";
mockFetch(manifest, new Map([[gzipName, assets.get(gzipName).subarray(0, -1)]]));
await assert.rejects(FusionWeb.load(), { message: "Size mismatch for " + gzipName });
console.log("Web end-to-end: manifest version, SHA-256, size mismatch and no-Web-Crypto fallback passed.");
