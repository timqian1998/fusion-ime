const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true });
const dictionaryNames = [
  "zh_lexicon", "zh_bigram", "ja_lexicon", "ja_kanji_mandarin", "loanwords",
  "en_words", "radical_aux", "ja_mixed", "en_bigram", "ja_bigram",
];

async function fetchAsset(directory, name, signal) {
  const response = await fetch(new URL(name, directory), {
    mode: "same-origin", redirect: "error", credentials: "omit", signal,
  });
  if (!response.ok) throw new Error(`Could not load ${name} (HTTP ${response.status})`);
  return response;
}

function validAsset(entry, name) {
  const validSize = (bytes, limit) => Number.isInteger(bytes) && bytes > 0 && bytes <= limit;
  const validHash = (hash) => typeof hash === "string" && /^[a-f0-9]{64}$/.test(hash);
  return entry?.file === name && validSize(entry.bytes, 20_000_000) &&
    validSize(entry.gzip_bytes, 30_000_000) && validHash(entry.sha256) && validHash(entry.gzip_sha256);
}

function validateManifest(manifest) {
  if (manifest?.version !== 2) throw new Error("Unsupported Fusion IME manifest version");
  if (!Array.isArray(manifest.dictionaries) || !validAsset(manifest.wasm, "fusion_web.wasm")) {
    throw new Error("Invalid Fusion IME manifest");
  }
  const kinds = new Set();
  let totalBytes = 0;
  for (const entry of manifest.dictionaries) {
    const kind = entry?.kind;
    if (!Number.isInteger(kind) || kind < 1 || kind > dictionaryNames.length ||
        kinds.has(kind) || !validAsset(entry, `${dictionaryNames[kind - 1]}.dict`)) {
      throw new Error("Invalid dictionary entry in Fusion IME manifest");
    }
    kinds.add(kind);
    totalBytes += entry.bytes;
  }
  if (totalBytes > 30_000_000 || totalBytes !== manifest.dictionary_bytes ||
      dictionaryNames.slice(0, 8).some((_, i) => !kinds.has(i + 1))) {
    throw new Error("Invalid dictionary pack size or missing dictionary");
  }
}

function readResult(wasm, pointer) {
  const result = JSON.parse(decoder.decode(new Uint8Array(
    wasm.memory.buffer, pointer >>> 0, wasm.result_len(),
  )));
  if (result.error) throw new Error(result.error);
  return result;
}

function allocate(wasm, bytes) {
  const pointer = wasm.alloc(bytes) >>> 0;
  if (!pointer) throw new Error("Could not allocate Fusion IME input buffer");
  return pointer;
}

async function readStream(stream, output, file, progress) {
  const reader = stream.getReader();
  let offset = 0;
  try {
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (offset + value.byteLength > output.byteLength) throw new Error(`Size mismatch for ${file}`);
      output.set(value, offset);
      offset += value.byteLength;
      progress?.(value.byteLength);
    }
    if (offset !== output.byteLength) throw new Error(`Size mismatch for ${file}`);
  } catch (error) {
    await reader.cancel().catch(() => {});
    throw error;
  } finally {
    reader.releaseLock();
  }
}

async function downloadAssets(directory, entries, gzip, progress) {
  const controller = new AbortController();
  const downloads = new Array(entries.length);
  let next = 0;
  async function worker() {
    while (next < entries.length && !controller.signal.aborted) {
      const index = next++;
      const { file, bytes, gzip_bytes } = entries[index];
      const name = gzip ? `${file}.gz` : file;
      const size = gzip ? gzip_bytes : bytes;
      const response = await fetchAsset(directory, name, controller.signal);
      // The first entry is Wasm. Existing callers show dictionary progress only.
      const report = index === 0 ? undefined : (count) => progress(count, file);
      if (response.body) {
        downloads[index] = new Uint8Array(size);
        await readStream(response.body, downloads[index], name, report);
      } else {
        const data = new Uint8Array(await response.arrayBuffer());
        if (data.byteLength !== size) throw new Error(`Size mismatch for ${name}`);
        downloads[index] = data;
        report?.(size);
      }
    }
  }
  try {
    await Promise.all(Array.from({ length: Math.min(4, entries.length) }, worker));
  } catch (error) {
    controller.abort();
    throw error;
  }
  return downloads;
}

async function verifyBytes(data, { file, bytes, sha256 }) {
  if (data.byteLength !== bytes) throw new Error(`Size mismatch for ${file}`);
  const subtle = globalThis.crypto?.subtle;
  if (typeof subtle?.digest === "function") {
    const digest = new Uint8Array(await subtle.digest("SHA-256", data));
    const hex = Array.from(digest, (byte) => byte.toString(16).padStart(2, "0")).join("");
    if (hex !== sha256) throw new Error(`SHA-256 mismatch for ${file}`);
  }
}

function decompress(data) {
  return new Blob([data]).stream().pipeThrough(new DecompressionStream("gzip"));
}

async function loadDictionary(wasm, data, entry, gzip) {
  const { kind, file, bytes } = entry;
  const pointer = allocate(wasm, bytes);
  try {
    const output = new Uint8Array(wasm.memory.buffer, pointer, bytes);
    if (gzip) {
      await readStream(decompress(data), output, file);
      await verifyBytes(output, entry);
    } else {
      await verifyBytes(data, entry);
      output.set(data);
    }
    readResult(wasm, wasm.load_dict(kind));
  } finally {
    wasm.dealloc();
  }
}

export class FusionWeb {
  #wasm;

  constructor(wasm) {
    this.#wasm = wasm;
  }

  static async load({ base = "try/", scheme = "quanpin", onProgress } = {}) {
    if (typeof base !== "string" || /^[\s]*([a-z][a-z\d+.-]*:|[/\\]{2})/i.test(base)) {
      throw new TypeError("Fusion IME assets require a same-origin relative base");
    }
    const directory = new URL(base.endsWith("/") ? base : `${base}/`,
      globalThis.document?.baseURI ?? globalThis.location.href);
    if (directory.origin !== globalThis.location.origin || directory.search || directory.hash) {
      throw new TypeError("Fusion IME assets require a same-origin relative base");
    }
    const manifest = await (await fetchAsset(directory, "manifest.json")).json();
    validateManifest(manifest);
    const gzip = typeof globalThis.DecompressionStream === "function";
    const { wasm, dictionaries } = manifest;
    const totalBytes = dictionaries.reduce((total, entry) =>
      total + (gzip ? entry.gzip_bytes : entry.bytes), 0);
    let loadedBytes = 0;
    onProgress?.({ loadedBytes, totalBytes, file: null });
    const downloads = await downloadAssets(directory, [wasm, ...dictionaries], gzip, (bytes, file) => {
      loadedBytes += bytes;
      onProgress?.({ loadedBytes, totalBytes, file });
    });
    let wasmBytes = downloads.shift();
    if (gzip) {
      const output = new Uint8Array(wasm.bytes);
      await readStream(decompress(wasmBytes), output, wasm.file);
      wasmBytes = output;
    }
    await verifyBytes(wasmBytes, wasm);
    const { instance } = await WebAssembly.instantiate(wasmBytes);
    for (const entry of dictionaries) {
      await loadDictionary(instance.exports, downloads.shift(), entry, gzip);
    }
    const ime = new FusionWeb(instance.exports);
    ime.#call("init", { scheme });
    return ime;
  }

  #call(op, fields) {
    const wasm = this.#wasm;
    const bytes = encoder.encode(JSON.stringify({ op, now_ms: Date.now(), ...fields }));
    const pointer = allocate(wasm, bytes.byteLength);
    new Uint8Array(wasm.memory.buffer, pointer, bytes.byteLength).set(bytes);
    return readResult(wasm, wasm.call());
  }

  key(key) { return this.#call("key", { key }); }
  select(index) { return this.#call("select", { index }); }
  page(delta) { return this.#call("page", { delta }); }
  clear() { return this.#call("clear"); }
  setScheme(scheme) { return this.#call("set_scheme", { scheme }); }
  setContext(text) {
    const tail = Array.from(text.slice(-512)).slice(-256).join("");
    return this.#call("set_context", { text: tail });
  }
}
