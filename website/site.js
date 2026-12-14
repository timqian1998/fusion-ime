// 融合输入法 项目网页：首屏的候选窗演示、在线试打和背景着色器。
// No dependencies and no storage. Data: ime-demo-data.js. Requests happen only after the
// visitor asks: the trial's own files (fusion-web.js, try/), and one GitHub API call when a
// download button is clicked, to check that the installer is already on the latest release.
(() => {
  "use strict";

  const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)");
  const EASE = "cubic-bezier(.2,.8,.2,1)";
  const LANG = { zh: "zh-Hans", ja: "ja", en: "en" };

  // Timings (ms). Tune here.
  const T = {
    key: [118, 96, 132, 104, 140, 92, 124, 110], // per keystroke, cycled
    seed: 1500, // the finished first page rests before the first commit
    hold: 2000, // final candidate page before the commit
    commit: 560, // the first candidate glides into the text field
    shown: 1500, // committed text stays
    clear: 280,
    gap: 320,
    move: 260, // re-ranked candidates glide to their new slots
    enter: 200,
    width: 260,
  };

  /* ---------- Shared pause state (the demo and the ground) ---------- */

  const listeners = new Set();
  const state = {
    paused: false,
    set(paused) {
      this.paused = paused;
      listeners.forEach((fn) => fn(paused));
    },
  };

  // A timer that stops while paused. setTimeout keeps the beat even where rAF is throttled.
  function sleep(ms) {
    return new Promise((resolve) => {
      let left = ms;
      let started = 0;
      let timer = 0;
      const done = () => {
        listeners.delete(onPause);
        resolve();
      };
      const go = () => {
        started = performance.now();
        timer = setTimeout(done, Math.max(0, left));
      };
      const onPause = (paused) => {
        if (paused) {
          clearTimeout(timer);
          left -= performance.now() - started;
        } else {
          go();
        }
      };
      listeners.add(onPause);
      if (!state.paused) go();
    });
  }

  /* ---------- Candidate window demo ---------- */

  function cell(candidate) {
    const [text, lang, note] = candidate;
    const el = document.createElement("span");
    el.className = "ime-c";
    el.dataset.k = `${text}|${lang}`;
    el.innerHTML = '<span class="ime-n"></span><span class="ime-t"></span><span class="ime-r"></span>';
    const t = el.querySelector(".ime-t");
    t.textContent = text;
    if (LANG[lang]) t.lang = LANG[lang];
    setNote(el, note);
    return el;
  }

  function setNote(el, note) {
    const r = el.querySelector(".ime-r");
    r.textContent = note || "";
    r.lang = note && /[぀-ヿ]/.test(note) ? "ja" : "";
  }

  function setupDemo(stage) {
    const data = window.IME_DEMO;
    if (!Array.isArray(data) || !data.length) return;
    const captions = JSON.parse(stage.dataset.captions || "[]");
    const spaceLabel = stage.dataset.space || "Space";
    const frame = stage.querySelector(".demo-frame");
    const win = stage.querySelector(".ime");
    const row = stage.querySelector(".ime-row");
    const hl = stage.querySelector(".ime-hl");
    const preedit = stage.querySelector(".ime-preedit");
    const page = stage.querySelector(".ime-page");
    const field = stage.querySelector(".demo-typed");
    const comp = stage.querySelector(".demo-comp"); // inline composition, as in a real text box
    const key = stage.querySelector(".demo-key");
    const caption = stage.querySelector(".demo-caption");

    const anim = (el, keyframes, options) =>
      el.animate(keyframes, { easing: EASE, fill: "none", ...options });
    // The autoplay loop runs in generations. Stopping it bumps the generation, and every
    // wait of an older loop then never resolves, so a stale loop cannot touch the window.
    let gen = 0;
    const current = (promise) => {
      const g = gen;
      return promise.then(() => (g === gen ? undefined : new Promise(() => {})));
    };
    const wait = (ms) => current(sleep(ms));
    // Wait for an animation, but never longer than its own length: frames can be throttled.
    // Stopping the loop cancels its animations, so this has to check the generation too.
    const settle = (a, ms) => current(Promise.race([a.finished.catch(() => {}), sleep(ms + 40)]));
    let hlAnim = null;
    let widthAnim = null;

    // Animations are interrupted mid-flight while typing: always start from what is on screen.
    function placeHighlight(animate) {
      const first = row.querySelector(".ime-c");
      if (!first) return;
      const from = hl.getBoundingClientRect().width;
      hlAnim?.cancel();
      const to = first.offsetWidth;
      hl.style.width = `${to}px`;
      hl.style.height = `${first.offsetHeight}px`;
      hl.style.transform = `translateX(${first.offsetLeft}px)`;
      if (animate && from && Math.abs(from - to) > 0.5) {
        hlAnim = anim(hl, [{ width: `${from}px` }, { width: `${to}px` }], { duration: T.move });
      }
    }

    function updateClip() {
      row.classList.toggle("is-clipped", row.scrollWidth > row.clientWidth + 1);
    }

    // Swap in a new page of candidates. Cells that stay glide to their new slot (FLIP).
    function render(cands, animate = true) {
      const before = new Map();
      const rowLeft = row.getBoundingClientRect().left;
      for (const el of row.querySelectorAll(".ime-c")) {
        before.set(el.dataset.k, { el, x: el.getBoundingClientRect().left - rowLeft });
      }
      const oldWidth = win.getBoundingClientRect().width;
      widthAnim?.cancel();
      const used = new Set();
      const next = cands.map((c, i) => {
        const k = `${c[0]}|${c[1]}`;
        const prior = !used.has(k) && before.get(k);
        used.add(k);
        const el = prior ? prior.el : cell(c);
        if (prior) setNote(el, c[2]);
        el.querySelector(".ime-n").textContent = String(i + 1);
        el.classList.toggle("is-first", i === 0);
        return { el, prior, i };
      });
      for (const [k, { el }] of before) if (!used.has(k)) el.remove();
      for (const { el } of next) row.appendChild(el);

      win.style.width = "";
      const newWidth = win.getBoundingClientRect().width;
      placeHighlight(animate);
      updateClip();
      if (!animate) return;
      if (Math.abs(newWidth - oldWidth) > 1) {
        widthAnim = anim(win, [{ width: `${oldWidth}px` }, { width: `${newWidth}px` }], { duration: T.width });
      }
      for (const { el, prior, i } of next) {
        if (prior) {
          el.getAnimations().forEach((a) => a.cancel());
          const dx = prior.x - el.offsetLeft;
          if (dx) anim(el, [{ transform: `translateX(${dx}px)` }, { transform: "none" }], { duration: T.move });
        } else {
          anim(el, [{ opacity: 0, transform: "translateY(5px)" }, { opacity: 1, transform: "none" }], {
            duration: T.enter,
            delay: Math.min(i, 8) * 14,
            fill: "backwards",
          });
        }
      }
    }

    function press(label) {
      key.textContent = label;
      key.classList.add("is-on");
      anim(key, [{ transform: "translateY(2px) scale(.94)" }, { transform: "none" }], { duration: 140 });
    }

    function setCaption(index) {
      const text = captions[index] || "";
      if (caption.textContent === text) return;
      const g = gen;
      settle(anim(caption, [{ opacity: 1 }, { opacity: 0 }], { duration: 120 }), 120).then(() => {
        if (g !== gen) return;
        caption.textContent = text;
        anim(caption, [{ opacity: 0, transform: "translateY(3px)" }, { opacity: 1, transform: "none" }], {
          duration: 220,
        });
      });
    }

    async function showWindow() {
      if (!win.hidden) return;
      win.hidden = false;
      await settle(
        anim(win, [{ opacity: 0, transform: "translateY(-4px) scale(.985)" }, { opacity: 1, transform: "none" }], {
          duration: 180,
        }),
        180,
      );
    }

    async function hideWindow() {
      const g = gen;
      await settle(
        anim(win, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(4px) scale(.985)" }], {
          duration: 200,
        }),
        200,
      );
      if (g === gen) win.hidden = true;
    }

    // The first candidate glides from the window into the text field.
    async function commit() {
      const source = row.querySelector(".ime-c .ime-t");
      const word = document.createElement("span");
      word.className = "demo-word";
      word.textContent = source.textContent;
      if (source.lang) word.lang = source.lang;
      field.appendChild(word);
      comp.textContent = "";
      const box = frame.getBoundingClientRect();
      const from = source.getBoundingClientRect();
      const to = word.getBoundingClientRect();
      word.style.visibility = "hidden";
      const ghost = word.cloneNode(true);
      ghost.className = "demo-ghost";
      ghost.style.visibility = "";
      ghost.style.left = `${to.left - box.left}px`;
      ghost.style.top = `${to.top - box.top}px`;
      frame.appendChild(ghost);
      const dx = from.left - to.left;
      const dy = from.top - to.top;
      const fromColour = getComputedStyle(source).color;
      const toColour = getComputedStyle(field).color;
      press(spaceLabel);
      const glide = anim(
        ghost,
        [
          { transform: `translate(${dx}px, ${dy}px)`, color: fromColour },
          { transform: "none", color: toColour },
        ],
        { duration: T.commit },
      );
      wait(110).then(hideWindow);
      await settle(glide, T.commit);
      word.style.visibility = "";
      ghost.remove();
    }

    async function clearField() {
      const words = [...field.querySelectorAll(".demo-word")];
      await Promise.all(words.map((w) => settle(anim(w, [{ opacity: 1 }, { opacity: 0 }], { duration: T.clear }), T.clear)));
      words.forEach((w) => w.remove());
      key.classList.remove("is-on");
    }

    async function type(scenario) {
      // The first key's page is in place before the window appears.
      press(scenario.keys[0]);
      preedit.textContent = scenario.keys[0];
      comp.textContent = scenario.keys[0];
      render(scenario.frames[0], false);
      await showWindow();
      await wait(T.key[0]);
      for (let i = 1; i < scenario.keys.length; i += 1) {
        press(scenario.keys[i]);
        preedit.textContent = scenario.keys.slice(0, i + 1);
        comp.textContent = preedit.textContent;
        render(scenario.frames[i]);
        await wait(T.key[i % T.key.length]);
      }
      if (scenario.final !== scenario.keys) preedit.textContent = scenario.final;
    }

    async function run() {
      // The first scenario's finished page is already on screen (from the HTML, or reset()).
      render(data[0].frames.at(-1), false);
      setCaption(0);
      await wait(T.seed);
      for (let s = 0, first = true; ; s = (s + 1) % data.length, first = false) {
        if (!first) {
          setCaption(s);
          await type(data[s]);
          await wait(T.hold);
        }
        await commit();
        await wait(T.shown);
        await clearField();
        await wait(T.gap);
      }
    }

    // Stop the loop and empty the box, mid-animation or not.
    function halt() {
      gen += 1;
      for (const a of stage.getAnimations({ subtree: true })) a.cancel();
      frame.querySelectorAll(".demo-ghost").forEach((g) => g.remove());
      field.replaceChildren();
      comp.textContent = "";
      key.classList.remove("is-on");
      win.hidden = true;
      row.querySelectorAll(".ime-c").forEach((el) => el.remove());
    }

    // Back to the opening state of the HTML, then play again.
    function resume() {
      halt();
      comp.textContent = data[0].keys;
      preedit.textContent = data[0].final;
      page.textContent = "‹ 1 ›";
      caption.textContent = captions[0] || "";
      win.hidden = false;
      render(data[0].frames.at(-1), false);
      if (!reduceMotion.matches) run();
    }

    // Layout-dependent pieces need the final fonts.
    const start = () => {
      placeHighlight(false);
      updateClip();
      if (!reduceMotion.matches) run();
    };
    (document.fonts ? document.fonts.ready : Promise.resolve()).then(start);
    addEventListener("resize", () => {
      placeHighlight(false);
      updateClip();
    });

    listeners.add((paused) => {
      for (const a of stage.getAnimations({ subtree: true })) paused ? a.pause() : a.play();
    });

    setupTry(stage, { render, halt, resume, field, comp, preedit, page, win, row, caption });
  }

  /* ---------- Try it: the real engine, compiled to WebAssembly, typing in the box ---------- */

  const TRY_KEYS = new Set([
    "Backspace", "Escape", "Enter", "Tab", "PageUp", "PageDown",
    "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown",
  ]);

  function setupTry(stage, demo) {
    const bar = stage.querySelector("[data-try]");
    if (!bar || typeof WebAssembly !== "object") return;
    const { render, field, comp, preedit, page, win, row, caption } = demo;
    const box = stage.querySelector(".demo-field");
    const startButton = bar.querySelector("[data-try-start]");
    const note = bar.querySelector(".try-note");
    const tools = bar.querySelector(".try-tools");
    const schemes = [...bar.querySelectorAll("[data-scheme]")];
    const text = (name, vars = {}) =>
      (bar.dataset[name] || "").replace(/\{(\w+)\}/g, (_, k) => String(vars[k] ?? ""));
    // Shuangpin layouts get examples typed in that layout (data-ready-xiaohe, data-ready-weiruan).
    const readyText = () => {
      const own = "ready" + scheme.charAt(0).toUpperCase() + scheme.slice(1);
      return bar.dataset[own] ? text(own) : text("ready");
    };

    bar.hidden = false;
    // Phones and tablets have no key events worth the name: offer it on a computer instead.
    if (matchMedia("(hover: none) and (pointer: coarse)").matches) {
      startButton.hidden = true;
      note.textContent = text("touch");
      return;
    }
    stage.classList.add("can-try");

    const progress = document.createElement("span");
    progress.className = "try-progress";
    progress.setAttribute("aria-hidden", "true");
    box.appendChild(progress);
    const live = document.createElement("p");
    live.className = "sr-only";
    live.setAttribute("aria-live", "polite");
    stage.appendChild(live);

    let ime = null;
    let loading = null;
    let trying = false;
    let typed = "";
    let scheme = "quanpin";
    let announceTimer = 0;
    const say = (message) => {
      caption.textContent = message;
    };
    const focusBox = () => box.focus({ preventScroll: true });

    function load() {
      loading ??= import("./fusion-web.js")
        .then(({ FusionWeb }) => {
          stage.classList.add("is-loading");
          return FusionWeb.load({
            base: bar.dataset.base || "try/",
            scheme,
            onProgress({ loadedBytes, totalBytes }) {
              progress.style.transform = `scaleX(${totalBytes ? loadedBytes / totalBytes : 0})`;
              if (trying) {
                say(text("loading", {
                  n: (loadedBytes / 1e6).toFixed(1),
                  t: (totalBytes / 1e6).toFixed(1),
                }));
              }
            },
          });
        })
        .finally(() => stage.classList.remove("is-loading"));
      return loading;
    }

    // Keep only the tail of the typed text in view, as a one-line box scrolls.
    function showTyped() {
      const chars = Array.from(typed);
      let from = Math.max(0, chars.length - 80);
      field.textContent = chars.slice(from).join("");
      while (box.scrollWidth > box.clientWidth + 1 && from < chars.length) {
        from += 1;
        field.textContent = `…${chars.slice(from).join("")}`;
      }
    }

    function announce(view) {
      clearTimeout(announceTimer);
      announceTimer = setTimeout(() => {
        live.textContent = view.candidates
          .slice(0, 5)
          .map((c) => `${c.index} ${c.text}${c.note ? `（${c.note}）` : ""}`)
          .join("，");
      }, 400);
    }

    function paint(view) {
      if (view.commit) typed += view.commit;
      comp.textContent = `${view.selected}${view.remaining}`;
      const forced = view.forcedLanguage ? text(`force${view.forcedLanguage[0].toUpperCase()}${view.forcedLanguage.slice(1)}`) : "";
      preedit.textContent = forced ? `${view.composition} · ${forced}` : view.composition;
      page.innerHTML =
        `<span class="ime-pg${view.hasPrevious ? "" : " is-off"}" data-delta="-1">‹</span> ${view.page} ` +
        `<span class="ime-pg${view.hasNext ? "" : " is-off"}" data-delta="1">›</span>`;
      if (view.candidates.length) {
        win.hidden = false;
        render(
          view.candidates.map((c) => [c.text, c.language, c.note]),
          !reduceMotion.matches && !state.paused,
        );
      } else {
        win.hidden = true;
        row.querySelectorAll(".ime-c").forEach((el) => el.remove());
      }
      showTyped();
      announce(view);
    }

    // Every change to the committed text becomes the engine's context for the next word.
    function apply(view) {
      const before = typed;
      paint(view);
      if (typed !== before) ime.setContext(typed);
    }

    async function enter() {
      if (trying) return;
      trying = true;
      demo.halt();
      stage.classList.add("is-trying");
      startButton.hidden = true;
      note.hidden = true;
      tools.hidden = false;
      caption.removeAttribute("aria-hidden");
      caption.setAttribute("aria-live", "polite");
      box.removeAttribute("aria-hidden");
      box.setAttribute("role", "textbox");
      box.setAttribute("aria-label", text("label"));
      box.tabIndex = 0;
      typed = "";
      showTyped();
      page.textContent = "";
      preedit.textContent = "";
      focusBox();
      say(text("starting"));
      try {
        ime = await load();
      } catch (error) {
        loading = null;
        if (trying) say(text("error"));
        console.warn("Fusion IME trial:", error);
        return;
      }
      if (!trying) return;
      apply(ime.setScheme(scheme));
      ime.setContext(typed);
      say(document.activeElement === box ? readyText() : text("blur"));
    }

    function leave() {
      if (!trying) return;
      trying = false;
      if (ime) ime.clear();
      clearTimeout(announceTimer);
      live.textContent = "";
      stage.classList.remove("is-trying");
      tools.hidden = true;
      startButton.hidden = false;
      note.hidden = false;
      caption.setAttribute("aria-hidden", "true");
      caption.removeAttribute("aria-live");
      box.setAttribute("aria-hidden", "true");
      box.removeAttribute("role");
      box.removeAttribute("aria-label");
      box.removeAttribute("tabindex");
      box.blur();
      demo.resume();
    }

    startButton.addEventListener("click", enter);
    box.addEventListener("click", () => (trying ? focusBox() : enter()));
    bar.querySelector("[data-try-stop]").addEventListener("click", leave);

    box.addEventListener("focus", () => trying && ime && say(readyText()));
    box.addEventListener("blur", () => trying && ime && say(text("blur")));

    box.addEventListener("keydown", (event) => {
      if (!trying) return;
      // A system input method is composing on top of ours.
      if (event.isComposing || event.key === "Process" || event.keyCode === 229) {
        event.preventDefault();
        say(text("ime"));
        return;
      }
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const key = event.key;
      const printable = key.length === 1 && key >= " " && key <= "~";
      if (!printable && !TRY_KEYS.has(key)) return;
      if (!ime) {
        if (key !== "Tab") event.preventDefault();
        return;
      }
      const view = ime.key(key);
      if (view.handled) {
        event.preventDefault();
        apply(view);
        return;
      }
      // Keys the session leaves alone edit the box like a plain text field. Tab moves focus.
      if (printable) {
        typed += key;
      } else if (key === "Backspace") {
        typed = Array.from(typed).slice(0, -1).join("");
      } else if (key === "Tab") {
        return;
      }
      event.preventDefault();
      apply(view);
      ime.setContext(typed);
    });

    // Clicking a candidate or a page arrow keeps the focus in the box.
    for (const el of [row, page]) {
      el.addEventListener("mousedown", (event) => trying && event.preventDefault());
    }
    row.addEventListener("click", (event) => {
      const cell = trying && ime && event.target.closest(".ime-c");
      if (!cell) return;
      apply(ime.select([...row.querySelectorAll(".ime-c")].indexOf(cell) + 1));
      focusBox();
    });
    page.addEventListener("click", (event) => {
      const arrow = trying && ime && event.target.closest(".ime-pg:not(.is-off)");
      if (!arrow) return;
      apply(ime.page(Number(arrow.dataset.delta)));
      focusBox();
    });

    for (const button of schemes) {
      button.addEventListener("click", () => {
        scheme = button.dataset.scheme;
        for (const other of schemes) other.setAttribute("aria-checked", String(other === button));
        if (ime && trying) {
          apply(ime.setScheme(scheme));
          say(readyText());
        }
        focusBox();
      });
    }
  }

  /* ---------- Engine flow diagram: lines between the nodes, pulses along them ---------- */

  function setupFlow(panel) {
    const svg = panel.querySelector(".flow-lines");
    const NS = "http://www.w3.org/2000/svg";
    const all = (sel) => [...panel.querySelectorAll(sel)];
    const stages = [
      [all(".flow-in"), all(".flow-lane")],
      [all(".flow-lane"), all(".flow-rank")],
      [all(".flow-rank"), all(".flow-out")],
    ];
    const draw = () => {
      const box = panel.getBoundingClientRect();
      svg.setAttribute("viewBox", `0 0 ${box.width} ${box.height}`);
      const paths = [];
      stages.forEach(([from, to], stage) => {
        for (const a of from) {
          for (const b of to) {
            const ra = a.getBoundingClientRect();
            const rb = b.getBoundingClientRect();
            let d;
            if (rb.left >= ra.right - 1) {
              // Side by side: leave from the right edge, arrive at the left edge.
              const [x1, y1] = [ra.right - box.left, ra.top + ra.height / 2 - box.top];
              const [x2, y2] = [rb.left - box.left, rb.top + rb.height / 2 - box.top];
              const mx = (x1 + x2) / 2;
              d = `M${x1} ${y1}C${mx} ${y1} ${mx} ${y2} ${x2} ${y2}`;
            } else {
              // Stacked: leave from the bottom, arrive at the top.
              const [x1, y1] = [ra.left + ra.width / 2 - box.left, ra.bottom - box.top];
              const [x2, y2] = [rb.left + rb.width / 2 - box.left, rb.top - box.top];
              const my = (y1 + y2) / 2;
              d = `M${x1} ${y1}C${x1} ${my} ${x2} ${my} ${x2} ${y2}`;
            }
            for (const name of ["base", "pulse"]) {
              const path = document.createElementNS(NS, "path");
              path.setAttribute("d", d);
              path.setAttribute("class", name);
              path.setAttribute("pathLength", "100");
              if (name === "pulse") path.style.setProperty("--stage", String(stage));
              paths.push(path);
            }
          }
        }
      });
      svg.replaceChildren(...paths);
    };
    (document.fonts ? document.fonts.ready : Promise.resolve()).then(draw);
    new ResizeObserver(draw).observe(panel);
  }

  /* ---------- Pause buttons: one state for every moving part on the page ---------- */

  function setupPause() {
    const buttons = [...document.querySelectorAll(".demo-pause")];
    if (reduceMotion.matches) return;
    for (const button of buttons) {
      button.hidden = false;
      button.addEventListener("click", () => state.set(!state.paused));
    }
    listeners.add((paused) => {
      document.documentElement.classList.toggle("is-paused", paused);
      for (const button of buttons) {
        button.setAttribute("aria-pressed", String(paused));
        button.setAttribute("aria-label", paused ? button.dataset.play : button.dataset.pause);
      }
    });
  }

  /* ---------- Hero ground: three soft inks drifting into each other ---------- */

  const VERT = `attribute vec2 p; void main(){ gl_Position = vec4(p, 0.0, 1.0); }`;
  const FRAG = `
precision mediump float;
uniform vec2 u_res;
uniform float u_time;
uniform vec3 u_base, u_a, u_b, u_c;
uniform float u_amount;

float hash(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p){
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
             mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}
float fbm(vec2 p){
  float v = 0.0, a = 0.5;
  for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + vec2(1.7, 9.2); a *= 0.5; }
  return v;
}
float blob(vec2 q, vec2 c, float r){ vec2 d = q - c; return exp(-dot(d, d) / (r * r)); }

void main(){
  vec2 uv = gl_FragCoord.xy / u_res;
  vec2 p = (gl_FragCoord.xy - 0.5 * u_res) / u_res.y;
  float t = u_time;
  // Domain warp: the field folds slowly, like ink spreading in water.
  vec2 w = vec2(fbm(p * 1.4 + vec2(0.0, t * 0.05)), fbm(p * 1.4 + vec2(5.2, -t * 0.04)));
  vec2 q = p + (w - 0.5) * 0.9;
  float a = blob(q, vec2(-0.62 + 0.12 * sin(t * 0.13), 0.18 + 0.08 * cos(t * 0.11)), 0.55);
  float b = blob(q, vec2(0.05 + 0.10 * cos(t * 0.09), 0.34 + 0.07 * sin(t * 0.15)), 0.48);
  float c = blob(q, vec2(0.66 + 0.10 * sin(t * 0.10 + 1.3), 0.12 + 0.09 * cos(t * 0.12)), 0.55);
  float total = a + b + c + 1e-4;
  vec3 ink = (u_a * a + u_b * b + u_c * c) / total;
  float cover = clamp(total, 0.0, 1.0) * u_amount;
  float fade = smoothstep(0.0, 0.55, uv.y); // calm towards the bottom edge
  vec3 col = mix(u_base, ink, cover * fade);
  col += (hash(gl_FragCoord.xy + t) - 0.5) / 255.0; // dither against banding
  gl_FragColor = vec4(col, 1.0);
}`;

  function rgb(value) {
    const probe = document.createElement("span");
    probe.style.color = value;
    document.body.appendChild(probe);
    const m = getComputedStyle(probe).color.match(/[\d.]+/g) || [0, 0, 0];
    probe.remove();
    return m.slice(0, 3).map((n) => Number(n) / 255);
  }

  function setupGround(canvas) {
    const gl = canvas.getContext("webgl", { antialias: false, alpha: false, powerPreference: "low-power" });
    if (!gl) return;
    const compile = (type, src) => {
      const s = gl.createShader(type);
      gl.shaderSource(s, src);
      gl.compileShader(s);
      return gl.getShaderParameter(s, gl.COMPILE_STATUS) ? s : null;
    };
    const vs = compile(gl.VERTEX_SHADER, VERT);
    const fs = compile(gl.FRAGMENT_SHADER, FRAG);
    if (!vs || !fs) return;
    const program = gl.createProgram();
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(program, "p");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    const u = (name) => gl.getUniformLocation(program, name);
    const uRes = u("u_res");
    const uTime = u("u_time");

    const colours = () => {
      const css = getComputedStyle(canvas);
      gl.uniform3fv(u("u_base"), rgb(css.getPropertyValue("--fx-base")));
      gl.uniform3fv(u("u_a"), rgb(css.getPropertyValue("--fx-a")));
      gl.uniform3fv(u("u_b"), rgb(css.getPropertyValue("--fx-b")));
      gl.uniform3fv(u("u_c"), rgb(css.getPropertyValue("--fx-c")));
      gl.uniform1f(u("u_amount"), parseFloat(css.getPropertyValue("--fx-amount")) || 0.5);
    };
    colours();

    // The field is soft, so half resolution is plenty.
    const SCALE = 0.5;
    const resize = () => {
      const w = Math.max(1, Math.round(canvas.clientWidth * SCALE));
      const h = Math.max(1, Math.round(canvas.clientHeight * SCALE));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
        gl.viewport(0, 0, w, h);
        gl.uniform2f(uRes, w, h);
      }
    };

    const offset = 40 + Math.random() * 60;
    let visible = true;
    let frozenAt = null;
    const draw = (seconds) => {
      resize();
      gl.uniform1f(uTime, seconds);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
    const loop = (now) => {
      if (visible && !state.paused && !document.hidden) draw(offset + now / 1000);
      requestAnimationFrame(loop);
    };

    new IntersectionObserver(([entry]) => (visible = entry.isIntersecting)).observe(canvas);
    new ResizeObserver(() => draw(frozenAt ?? offset + performance.now() / 1000)).observe(canvas);
    matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => {
      colours();
      draw(frozenAt ?? offset + performance.now() / 1000);
    });

    // Phones and reduced motion get one still frame of the field (battery, calm).
    const still = reduceMotion.matches || matchMedia("(max-width: 640px), (pointer: coarse)").matches;
    if (still) {
      frozenAt = offset;
      draw(frozenAt);
    } else {
      requestAnimationFrame(loop);
    }
    canvas.classList.add("is-ready");
  }

  /* ---------- Download buttons: say so when the release is not up yet ---------- */

  function setupDownloads() {
    const note = document.querySelector("[data-download-wait]");
    const links = document.querySelectorAll("a[data-asset]");
    if (!note || !links.length) return;
    const API = "https://api.github.com/repos/timqian1998/fusion-ime/releases/latest";
    let release = null;
    // Resolves to the asset names, [] when there is no release yet, or null when unknown.
    const assets = () => (release ??= fetch(API, {
      headers: { Accept: "application/vnd.github+json" },
      credentials: "omit",
      referrerPolicy: "no-referrer",
      // api.github.com can be slow from mainland China; do not hold the click for long.
      signal: "timeout" in AbortSignal ? AbortSignal.timeout(3000) : undefined,
    }).then((response) => {
      if (response.status === 404) return [];
      return response.ok ? response.json().then((data) => (data.assets ?? []).map((a) => a.name)) : null;
    }).catch(() => null));

    for (const link of links) {
      link.addEventListener("click", async (event) => {
        if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        const names = await assets();
        // Unknown (offline, rate limit, slow): just follow the link.
        if (names === null || names.includes(link.dataset.asset)) {
          location.href = link.href;
          return;
        }
        release = null; // ask again on the next click
        note.hidden = false;
        note.focus({ preventScroll: true });
        // On phones the cards stack, so the note may sit below the fold.
        note.scrollIntoView({ block: "nearest", behavior: reduceMotion.matches ? "auto" : "smooth" });
      });
    }
  }

  setupPause();
  setupDownloads();
  document.querySelectorAll("[data-ime-demo]").forEach(setupDemo);
  document.querySelectorAll("[data-flow]").forEach(setupFlow);
  document.querySelectorAll("canvas.hero-fx").forEach(setupGround);
})();
