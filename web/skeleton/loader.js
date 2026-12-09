// The skeleton's main-thread loader (TASK-M8-86, R-627). It reads the URL's flags, takes what only the main thread can
// measure, and starts the app in its layout. The layout flag: `?layout=main`, eframe's web runner on this thread, the
// default; or `?layout=worker`, a Web Worker on the OffscreenCanvas this loader transfers once, which has no real engine
// yet and so refuses to start, and the main thread's app runs, the reason recorded in the panel. A failure after the first
// frame is fatal. A page with no WebGPU says only that it is needed.
//
// In the worker layout this loader forwards what a worker cannot receive: pointer, wheel, keys, text, the clipboard's
// paste, copy and cut, focus and resize. Pointer moves are coalesced, one a frame (caching_contract Part 6a). All of it
// is undone when the worker layout is given up, or its hidden input would keep the keyboard from the app that replaces it.
//
// The panel's fields are published as `window.__principiaMeasure`, for the runner's scripts.
//
// The loading screen's bar (loading.js) is set from real progress only: the module's bytes fetched over its size, then
// the start-up's steps, then the first frame. `window.__principiaLoading` records the last, for the runner's scripts.
import init, { start_main, title } from "./gui.js";

const WORKER_START_TIMEOUT_MS = 30000;
const IDLE_LOOP_MS = 2000;
const COI_RELOAD_WAIT_MS = 1500;

const params = new URLSearchParams(location.search);
const measuring = params.has("measure");
const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

function publish(fields) {
  window.__principiaMeasure = fields;
}

// The bar's share of each stage: the module's download, its compile, then the start-up's steps; the first frame ends it.
const STAGES = { download: 0.6, compiled: 0.7, device: 0.78, field: 0.9, window: 0.96, ready: 1 };

function progress(stage, text) {
  window.__principiaLoading = stage;
  window.Loading?.set(STAGES[stage], text);
}

// The module's bytes, fetched here so the bar can follow them. The total is the size the build recorded beside it: the
// bytes a stream yields are the decoded ones, and a host that compresses reports the encoded size as the length.
// Don't hand init() a Response built over a piped stream: WebKit's streaming compile of a constructed Response failed
// with "Load failed". The bytes go to init() whole.
async function fetchModule() {
  const url = new URL("gui_bg.wasm", import.meta.url);
  const [response, sizeText] = await Promise.all([
    fetch(url),
    fetch(new URL("gui_bg.wasm.size", import.meta.url)).then((r) => (r.ok ? r.text() : "")).catch(() => ""),
  ]);
  if (!response.ok) throw new Error(`the module did not load: ${response.status}`);
  const total = Number(sizeText) || Number(response.headers.get("Content-Length")) || 0;
  const reader = response.body.getReader();
  const chunks = [];
  let received = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.byteLength;
    if (total) window.Loading?.set(STAGES.download * Math.min(1, received / total));
  }
  const bytes = new Uint8Array(received);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.byteLength;
  }
  return bytes;
}

// The page's one line where WebGPU is missing: no stand-in is drawn.
function needsWebGpu(environment) {
  window.Loading?.done();
  publish({ status: "failed", reason: "Needs WebGPU", ...environment });
  const note = document.createElement("p");
  note.id = "failed";
  note.textContent = "Needs WebGPU";
  document.getElementById("app").replaceWith(note);
}

// A panic in the app, which the wasm entry reports here: the page says so instead of freezing on its last frame.
window.__principiaPanic = (reason) => fatal(reason, {});

function fatal(reason, environment) {
  console.error(reason);
  window.Loading?.done();
  publish({ status: "failed", reason: String(reason), ...environment });
  const note = document.createElement("p");
  note.id = "failed";
  note.textContent = `The skeleton could not start: ${reason}`;
  document.getElementById("app").replaceWith(note);
}

// The empty requestAnimationFrame loop that measures the display, run before the app starts, so the app's frames cannot
// slow it. Bounded by a timer too: a hidden page gets no animation frames.
function idleLoop() {
  return new Promise((resolve) => {
    const stamps = [];
    const start = performance.now();
    const finish = () => resolve(stamps);
    const tick = (at) => {
      stamps.push(at);
      if (performance.now() - start < IDLE_LOOP_MS) requestAnimationFrame(tick);
      else finish();
    };
    requestAnimationFrame(tick);
    setTimeout(finish, IDLE_LOOP_MS + 500);
  });
}

// The wasm-threads probe: a wasm module on a shared WebAssembly.Memory, a second worker writing a value the first reads
// through Atomics. "ok", or why not.
function threadsProbe() {
  return new Promise((resolve) => {
    let workers = [];
    const finish = (result) => {
      clearTimeout(timer);
      workers.forEach((w) => w.terminate());
      resolve(result);
    };
    const timer = setTimeout(() => finish("timed out: the workers did not answer"), 5000);
    try {
      const memory = new WebAssembly.Memory({ initial: 1, maximum: 1, shared: true });
      workers = ["first", "second"].map((role) => {
        const worker = new Worker("probe-worker.js", { type: "module" });
        worker.onerror = (e) => finish(`the ${role} worker failed: ${e.message}`);
        worker.onmessageerror = () => finish(`the ${role} worker could not receive the shared memory`);
        return worker;
      });
      workers[0].onmessage = ({ data }) => finish(data);
      workers[1].onmessage = ({ data }) => { if (data !== "written") finish(data); };
      workers[0].postMessage({ role: "first", memory });
      workers[1].postMessage({ role: "second", memory });
    } catch (e) {
      finish(`${e.name}: ${e.message}`);
    }
  });
}

async function environment() {
  // A first load is reloaded by coi-serviceworker once its worker is in place: nothing is started for that reload.
  if (!crossOriginIsolated && navigator.serviceWorker && !navigator.serviceWorker.controller) {
    await new Promise((resolve) => setTimeout(resolve, COI_RELOAD_WAIT_MS));
  }
  if (!measuring) return null;
  return {
    crossOriginIsolated: self.crossOriginIsolated === true,
    sharedArrayBuffer: typeof SharedArrayBuffer !== "undefined",
    wasmThreads: await threadsProbe(),
    idleLoopMs: await idleLoop(),
    frameDelayMs: params.get("frame_delay_ms"),
    run: params.get("run"),
  };
}

function encode(environment, layout, fallbackReason) {
  return environment && JSON.stringify({ ...environment, layout, fallbackReason });
}

// A fresh canvas, in place of one whose control went to a failed worker.
function freshCanvas() {
  const old = document.getElementById("app");
  const canvas = old.cloneNode(false);
  old.replaceWith(canvas);
  return canvas;
}

// Two animation frames after the app's first frame has run, which is when its pixels are on screen.
function firstFramePresented() {
  return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
}

async function startMain(env, fallbackReason) {
  document.title = title();
  const canvas = document.getElementById("app");
  const first = new Promise((resolve, reject) => {
    start_main(
      canvas,
      encode(env, "main", fallbackReason),
      (json) => publish(JSON.parse(json)),
      (name) => progress(name),
      resolve,
    ).catch(reject);
  });
  await first;
  await firstFramePresented();
  progress("ready");
  window.Loading?.done();
  // eframe reads keys only while its canvas or its text agent has the focus.
  canvas.focus();
}

function canvasSize(canvas) {
  const dpr = devicePixelRatio;
  return [Math.round(canvas.clientWidth * dpr), Math.round(canvas.clientHeight * dpr), dpr];
}

// Installs the forwards; returns what undoes them.
function forward(worker, canvas) {
  const listening = new AbortController();
  const { signal } = listening;
  const post = (method, ...args) => worker.postMessage({ type: "call", method, args });
  const mods = (e) => [e.shiftKey, e.ctrlKey, e.altKey, e.metaKey];
  let moved = null;
  const flush = () => {
    if (moved) post("pointer_move", ...moved);
    moved = null;
  };
  canvas.addEventListener("pointermove", (e) => {
    if (!moved) requestAnimationFrame(flush);
    moved = [e.clientX, e.clientY];
  }, { signal });
  canvas.addEventListener("pointerleave", () => { flush(); post("pointer_gone"); }, { signal });
  const button = (pressed) => (e) => {
    flush();
    if (pressed) canvas.setPointerCapture(e.pointerId);
    post("pointer_button", e.clientX, e.clientY, e.button, pressed, ...mods(e));
    ime.focus();
    e.preventDefault();
  };
  canvas.addEventListener("pointerdown", button(true), { signal });
  canvas.addEventListener("pointerup", button(false), { signal });
  canvas.addEventListener("contextmenu", (e) => e.preventDefault(), { signal });
  canvas.addEventListener("wheel", (e) => {
    flush();
    post("wheel", e.deltaX, e.deltaY, e.deltaMode, ...mods(e));
    e.preventDefault();
  }, { passive: false, signal });
  // A hidden input holds the keyboard: typed text and compositions arrive on it, and the page's clipboard events.
  const ime = document.createElement("input");
  ime.id = "ime";
  ime.autocomplete = "off";
  document.body.append(ime);
  ime.focus();
  // One source of text, the input's value, taken by whichever event comes first: a browser may send a commit's
  // `compositionend` and final `input` in either order, and each carries the text in its own `data`.
  const typed = () => { if (ime.value) post("text", ime.value); ime.value = ""; };
  ime.addEventListener("input", (e) => { if (!e.isComposing) typed(); }, { signal });
  ime.addEventListener("compositionend", typed, { signal });
  // The invariant: a key the worker was told is down is always released. egui holds a key until a release under the name
  // it went down by, and takes its next press for a repeat, which the app's commands skip. So `down` records, for each
  // code, every name a press went on under and no release has followed: one code can have several (`1` down, Shift, `!`
  // repeat), and a keyup's own `key` may be neither (`7` down, AltGr, `{` up). `release` is the only way out of it, and
  // these reach it: the code's keyup, in or out of a composition; Cmd's keyup, for what the browser gave no keyup for
  // (egui #4724; eframe's `on_keyup` in `?layout=main`), but a modifier still held, which keeps its own, and Cmd alone,
  // since AltGr's release on Windows is a Control keyup and would let a key held across AltGr up early; blur, after which
  // no keyup comes here; and a fresh press of a code still recorded, which proves its release was lost, whatever lost it.
  const down = new Map();
  const release = (code, modifiers, keep) => {
    for (const name of down.get(code) ?? []) {
      if (keep?.(name)) continue;
      post("key", name, code, false, false, ...modifiers);
      down.get(code).delete(name);
    }
  };
  const key = (pressed) => (e) => {
    if (pressed && !e.repeat) release(e.code, mods(e));
    if (pressed && e.isComposing) return;
    // AltGr can report Ctrl and Alt as well (AltGr+Q, `@`, on a German layout on Windows). A character it types is text
    // alone: it stays with the input, and no key goes on for egui to read as Ctrl+Alt+A, a text field's select-all.
    const altGr = e.ctrlKey && !e.metaKey && e.getModifierState("AltGraph");
    if (pressed && altGr && (e.key.length === 1 || e.key === "Dead")) return;
    if (pressed) {
      if (!down.has(e.code)) down.set(e.code, new Set());
      down.get(e.code).add(e.key);
      post("key", e.key, e.code, true, e.repeat, ...mods(e));
    } else {
      release(e.code, mods(e));
      if (e.key === "Meta") {
        for (const code of down.keys()) release(code, mods(e), (name) => e.getModifierState(name));
      }
    }
    // A printable key stays with the input, for its text, as does the clipboard's chord; every other key is the app's.
    const chord = e.metaKey || e.ctrlKey;
    if (e.key.length !== 1 && e.key !== "Dead" && !chord) e.preventDefault();
    if (chord && !"vcx".includes(e.key.toLowerCase())) e.preventDefault();
  };
  addEventListener("keydown", key(true), { signal });
  addEventListener("keyup", key(false), { signal });
  addEventListener("paste", (e) => {
    post("paste", e.clipboardData.getData("text"));
    e.preventDefault();
  }, { signal });
  addEventListener("copy", (e) => { post("copy"); e.preventDefault(); }, { signal });
  addEventListener("cut", (e) => { post("cut"); e.preventDefault(); }, { signal });
  addEventListener("focus", () => { ime.focus(); post("focus", true); }, { signal });
  addEventListener("blur", () => {
    for (const code of down.keys()) release(code, [false, false, false, false]);
    post("focus", false);
  }, { signal });
  const resized = new ResizeObserver(() => post("resize", ...canvasSize(canvas)));
  resized.observe(canvas);
  return () => {
    listening.abort();
    resized.disconnect();
    ime.remove();
    moved = null;
  };
}

// Starts the worker layout; rejects with the reason it cannot run.
function startWorker(env) {
  return new Promise((resolve, reject) => {
    if (typeof OffscreenCanvas === "undefined") {
      reject("OffscreenCanvas is missing");
      return;
    }
    const canvas = document.getElementById("app");
    if (!canvas.transferControlToOffscreen) {
      reject("transferControlToOffscreen is missing");
      return;
    }
    const worker = new Worker("worker.js", { type: "module" });
    let started = false;
    let unforward = () => {};
    const stop = () => {
      worker.terminate();
      unforward();
    };
    const timer = setTimeout(() => {
      stop();
      reject(`the worker did not start in ${WORKER_START_TIMEOUT_MS} ms`);
    }, WORKER_START_TIMEOUT_MS);
    const failed = (reason) => {
      clearTimeout(timer);
      stop();
      if (started) fatal(reason, {});
      else reject(reason);
    };
    worker.onerror = (e) => failed(e.message || "the worker failed to load");
    worker.onmessage = ({ data }) => {
      switch (data.type) {
        case "started":
          started = true;
          clearTimeout(timer);
          document.title = title();
          resolve();
          break;
        case "failed":
          failed(data.reason);
          break;
        case "report":
          publish(JSON.parse(data.json));
          break;
        case "copy":
          navigator.clipboard.writeText(data.value).catch((e) => console.error("clipboard:", e));
          break;
        case "cursor":
          canvas.style.cursor = data.value;
          break;
      }
    };
    const [width, height, dpr] = canvasSize(canvas);
    const offscreen = canvas.transferControlToOffscreen();
    unforward = forward(worker, canvas);
    worker.postMessage(
      { type: "start", canvas: offscreen, environment: encode(env, "worker", null), width, height, dpr, isMac },
      [offscreen],
    );
  });
}

async function main() {
  const asked = params.get("layout") ?? "main";
  if (asked !== "worker" && asked !== "main") {
    fatal(`the layout flag ${JSON.stringify(asked)} is neither worker nor main`, {});
    return;
  }
  const env = await environment();
  window.__principiaLoading = "download";
  window.Loading?.set(0, "Loading");
  await init({ module_or_path: await fetchModule() });
  progress("compiled");
  // After the module, not before it: a browser with no WebGPU still fetches and instantiates the module, so the page's
  // browser check sees a module that browser cannot load. Don't move this above the module's load.
  if (!navigator.gpu) {
    needsWebGpu({ ...env, layout: asked });
    return;
  }
  if (asked === "main") {
    await startMain(env, null);
    return;
  }
  try {
    await startWorker(env);
  } catch (reason) {
    console.warn("the worker layout failed; falling back to the main thread:", reason);
    freshCanvas();
    await startMain(env, String(reason));
  }
}

main().catch((e) => (e === "Needs WebGPU" ? needsWebGpu({}) : fatal(e, {})));
