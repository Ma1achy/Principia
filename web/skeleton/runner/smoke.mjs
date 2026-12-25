// The browser smoke test: `node smoke.mjs <site directory> --browser chromium|webkit [--shots <dir>] [--control <name>]
// [--load-limit-ms <n>] [--only memory]`, and `node smoke.mjs --list-controls`.
//
// Serves the built site as Pages does (no isolation headers: coi-serviceworker supplies them), opens it in headless
// Chromium on its software WebGPU, or in headless WebKit, and holds the page to the criteria below. They are written
// before any run and are not moved to make one pass.
//
// Every browser, every phase (a failure names its check):
//   console      no console error and no unhandled promise rejection;
//   panic        no Rust panic reported through window.__principiaPanic;
//   webgpu       no WebGPU validation message and no lost device (Chromium; WebKit's Linux build has no WebGPU);
//   requests     no failed request and no non-2xx response for the site's own files;
//   loading      the loading screen is gone within LOAD_LIMIT_MS;
//   start        the page never says "The skeleton could not start";
//   watchdog     no gap between two animation frames longer than WATCHDOG_MS: a page that stops responding.
//   membrane     on the loaded page, over each transport: an edit sent to the engine's worker shows in a snapshot, 20
//                edits a frame apart give snapshots posted at least SNAPSHOT_GAP_MS apart by the worker's clock, and an edit that makes
//                the state too large to post is refused and clearing it brings the snapshots back, and the inspector's
//                worker answers a pixel with a whole trace, all within MEMBRANE_MS, the page's frames never MEMBRANE_GAP_MS apart.
// With WebGPU (Chromium):
//   blank        the figure's square is lit: at least MIN_LIT of its pixels are not black (the field's pixels arrive a
//                pass at a time, and a software-rendered page takes minutes to finish them, so how many colours they
//                hold is not asked here);
//   square       at 2560 × 1080, 1920 × 1080 and 1080 × 1920 the field's square is as wide as high within SQUARE_PX
//                pixels, lies inside the canvas, and is at least MIN_SIDE_PX wide;
//   interaction  after each step of the scripted pass (pan, wheel zoom, key zoom, hover, Overlays menu, a line set
//                toggled, a stain preset) no console error, no rejection, no panic, no WebGPU message, no failed
//                request, the animation frames keep coming, and the figure's square is still lit.
// With `--only memory` (Chromium), after the load criteria and in place of the rest:
//   memory       left idle on Explore from the opening view for IDLE_MS, the browser's processes together never rise
//                more than MEMORY_LIMIT_MB over the lowest they were at (each the median of three samples; all are read,
//                as a GPU process that grows and dies ends lower than it began). A sampling interval in
//                which the app's own allocations changed (its wasm heap, its live GPU buffers and textures) is left out:
//                a stage of the picture takes a hundred megabytes at once and keeps to it. If over a third of the
//                intervals changed, none is left out. The software GPU is slower than the display, which is what makes
//                unfinished frames pile up; those are in none of the app's counts. Every frame also sends FRAME_BYTES to the
//                GPU, so that a pile shows within the minute however little the app's own frames send;
//   held         in that minute the app's own allocations never pass HELD_LIMIT_MB, so what `memory` leaves out is bounded;
//   unseen       the app's heap was found, so that count means something;
//   watchdog     the minute gives at least LEAST_SAMPLES samples, and the page still draws in its second half.
// Without WebGPU (WebKit on Linux only; Chromium must have it and fails the webgpu check without): the app is WebGPU-only, so the page ends on the label "Needs WebGPU" and nothing
// else (no explanation text): a deliberate refusal, not a load failure. Every check above still applies to that page, and
// "could not start" fails it. The module is still fetched, compiled and instantiated first, so a module a browser cannot
// load fails here too.
//
// `--control <name>` breaks exactly one thing and passes only if the run then fails in the check that thing belongs to.
import { execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const MIN_LIT = 0.5;
const MIN_SIDE_PX = 200;
const SQUARE_PX = 1;
const WATCHDOG_MS = 5000;
const DEFAULT_LOAD_LIMIT_MS = 90_000;
// A figure that is not yet lit is given this long to be.
const SETTLE_MS = 8000;
const DWELL_MS = 2500;
const MEMBRANE_MS = 60_000;
// A control waits this long for what never comes, on one transport.
const MEMBRANE_CONTROL_MS = 30_000;
// The engine posts a snapshot at least 100 ms after the last. Don't time the arrivals: a busy page takes in two waiting
// messages back to back.
const SNAPSHOT_GAP_MS = 60;
// The first snapshot is held this long before it is posted, as a cold module on a busy machine holds it. The shared
// memory is given to the worker right after a post: a busy worker can take its first frames before that message.
const SLOW_WRITE_MS = 85;
// Under this the posts' times are printed.
const SNAPSHOT_PERIOD_MS = 100;
const MEMBRANE_GAP_MS = 1000;
const IDLE_MS = 60_000;
const SAMPLE_MS = 2000;
const MEMORY_LIMIT_MB = 100;
const FRAME_BYTES = 3_000_000;
const HELD_LIMIT_MB = 350;
const LEAST_SAMPLES = 15;
// The idle page is stopped here, before it takes the machine's memory: far over the limit already.
const MEMORY_RUNAWAY_MB = 500;
const VIEWPORTS = [
  { name: "21x9", width: 2560, height: 1080 },
  { name: "16x9", width: 1920, height: 1080 },
  { name: "portrait", width: 1080, height: 1920 },
];
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".png": "image/png", ".ico": "image/x-icon", ".webmanifest": "application/manifest+json" };

// What each control breaks, and the check that must catch it. `webgpu: true` needs the browser to have WebGPU.
const CONTROLS = {
  "module-404": { check: "requests", note: "the module is not found" },
  "no-webgpu": { check: "webgpu", chromiumOnly: true, note: "Chromium is given no WebGPU, so it would end on the refusal label" },
  "refusal-text": { check: "start", noGpu: true, note: "the refusal label carries explanation text" },
  "module-corrupt": { check: "start", note: "the module is not a module" },
  "site-file-404": { check: "requests", note: "a script the page asks for is not found" },
  "console-error": { check: "console", note: "the page logs an error" },
  rejection: { check: "console", note: "a promise is rejected and nothing catches it" },
  panic: { check: "panic", note: "the app reports a panic" },
  "slow-load": { check: "loading", note: "the load limit is 100 ms", limit: 100 },
  hang: { check: "watchdog", note: "the main thread is held past the watchdog" },
  "edit-lost": { check: "membrane", note: "the engine's worker drops the edits it is sent" },
  "snapshot-flood": { check: "membrane", note: "the engine's worker posts a snapshot every frame" },
  "frame-spaced": { check: "membrane", note: "the engine spaces snapshots by their frames' starts, not their posts" },
  "engine-reopened": { check: "membrane", note: "the engine is opened again when the shared memory arrives" },
  "refusal-ends": { check: "membrane", note: "the engine's worker stops at the first snapshot refused" },
  "inspector-lost": { check: "membrane", note: "the inspector's worker never answers" },
  shader: { check: "webgpu", webgpu: true, note: "the browser is given a shader it refuses" },
  "device-lost": { check: "webgpu", webgpu: true, note: "the WebGPU device is destroyed" },
  blank: { check: "blank", webgpu: true, note: "the figure is drawn black" },
  "not-square": { check: "square", webgpu: true, note: "the field's square is reported stretched" },
  unpaced: { check: "memory", webgpu: true, only: "memory", note: "every frame is said to be finished at once, so the app never waits for the GPU" },
  "heap-steps": { check: "held", webgpu: true, only: "memory", note: "the app's heap grows 200 MB at a time and keeps it" },
  "interaction-error": { check: "interaction", webgpu: true, note: "a pointer press logs an error" },
  "interaction-blank": { check: "interaction", webgpu: true, note: "a wheel step blanks the figure" },
};

const args = process.argv.slice(2);
if (args.includes("--list-controls")) {
  for (const [name, c] of Object.entries(CONTROLS)) console.log(`${name}\t${c.check}\t${c.webgpu ? "webgpu" : "any"}\t${c.note}`);
  process.exit(0);
}
const option = (flag) => (args.includes(flag) ? args[args.indexOf(flag) + 1] : null);
const flagValues = new Set(["--browser", "--shots", "--control", "--load-limit-ms", "--only"].map(option));
const site = args.find((a) => !a.startsWith("--") && !flagValues.has(a));
const browserName = option("--browser") ?? "chromium";
const shotsDir = option("--shots");
const controlName = option("--control");
const control = controlName ? CONTROLS[controlName] : null;
if (controlName && !control) throw new Error(`no control named ${controlName}; --list-controls names them`);
const only = control?.only ?? option("--only");
if (!site || !["chromium", "webkit"].includes(browserName) || ![null, "memory"].includes(only)) {
  throw new Error("usage: node smoke.mjs <site directory> --browser chromium|webkit [--shots <dir>] [--control <name>] [--only memory]");
}
const loadLimit = Number(option("--load-limit-ms") ?? control?.limit ?? DEFAULT_LOAD_LIMIT_MS);

const playwright = await import("@playwright/test").catch(() => createRequire(import.meta.url)("playwright"));
const launcher = playwright[browserName];

if (control?.webgpu && browserName === "webkit") {
  console.log(`control ${controlName}: needs WebGPU, which WebKit on Linux lacks: skipped`);
  process.exit(0);
}
if (control?.chromiumOnly && browserName !== "chromium") {
  console.log(`control ${controlName}: only Chromium must have WebGPU: skipped`);
  process.exit(0);
}
if (control?.noGpu && browserName !== "webkit") {
  console.log(`control ${controlName}: needs a browser with no WebGPU: skipped`);
  process.exit(0);
}
const failures = [];
const fail = (check, text) => failures.push({ check, text: String(text).slice(0, 300) });

// The site's files as Pages serves them; a control changes what one answers.
const requested = [];
const server = createServer(async (request, response) => {
  const path = normalize(new URL(request.url, "http://localhost").pathname);
  const name = path.endsWith("/") ? "index.html" : path.slice(1);
  requested.push(name);
  const send = (status, body, type) => {
    response.writeHead(status, { "Content-Type": type });
    response.end(body);
  };
  if (controlName === "refusal-text" && name === "loader.js") {
    const text = (await readFile(join(site, name), "utf8")).replace('note.textContent = "Needs WebGPU";', 'note.textContent = "Needs WebGPU: this browser has none";');
    return send(200, text, "text/javascript");
  }
  if (name === "timed-worker.js") return send(200, 'import "./stamp.js"; import "./engine-worker.js";', "text/javascript");
  if (name === "stamp.js") {
    const text = `
      const post = self.postMessage.bind(self);
      let held = false;
      let late = null;
      let given = false;
      self.addEventListener("message", (e) => {
        if (given || !e.data.shared) return;
        e.stopImmediatePropagation();
        late = e.data;
      });
      self.postMessage = (m) => {
        const until = performance.now() + (held || m.type !== "snapshot" ? 0 : ${SLOW_WRITE_MS});
        while (performance.now() < until);
        post({ ...m, at: performance.now() });
        if (m.type !== "snapshot") return;
        held = true;
        if (given || !late) return;
        given = true;
        queueMicrotask(() => self.dispatchEvent(new MessageEvent("message", { data: late })));
      };`;
    return send(200, text, "text/javascript");
  }
  if (controlName === "snapshot-flood" && name === "engine-worker.js") {
    const text = (await readFile(join(site, name), "utf8")).replace("engine_frame(performance.now())", "engine_frame(1000 * performance.now())");
    return send(200, text, "text/javascript");
  }
  if (controlName === "frame-spaced" && name === "engine-worker.js") {
    const text = (await readFile(join(site, name), "utf8")).replace("engine_posted(performance.now());", "");
    return send(200, text, "text/javascript");
  }
  if (controlName === "engine-reopened" && name === "engine-worker.js") {
    const text = (await readFile(join(site, name), "utf8")).replace("engine_shared_input(data.shared)", "(engine_open(), engine_shared_input(data.shared))");
    return send(200, text, "text/javascript");
  }
  if (controlName === "refusal-ends" && name === "engine-worker.js") {
    const text = (await readFile(join(site, name), "utf8")).replace("refusing = true;", "return;");
    return send(200, text, "text/javascript");
  }
  if (controlName === "edit-lost" && name === "engine-worker.js") {
    const text = (await readFile(join(site, name), "utf8")).replace("engine_set_field(data.cells, data.text)", "void 0");
    return send(200, text, "text/javascript");
  }
  if (controlName === "inspector-lost" && name === "inspector-worker.js") return send(200, "self.onmessage = () => {};", "text/javascript");
  if (controlName === "module-404" && name === "gui_bg.wasm") return send(404, "", "text/plain");
  if (controlName === "site-file-404" && name === "favicon-animated.js") return send(404, "", "text/plain");
  if (controlName === "module-corrupt" && name === "gui_bg.wasm") return send(200, Buffer.alloc(1 << 20, 7), "application/wasm");
  try {
    send(200, await readFile(join(site, name)), TYPES[extname(name)] ?? "application/octet-stream");
  } catch {
    send(404, "", "text/plain");
  }
}).listen(0, "127.0.0.1");
await new Promise((resolve) => server.once("listening", resolve));
const origin = `http://localhost:${server.address().port}`;

const launchArgs = browserName === "chromium"
  ? ["--enable-unsafe-webgpu", "--enable-features=Vulkan,WebGPU", "--use-angle=swiftshader", "--use-webgpu-adapter=swiftshader", "--ignore-gpu-blocklist", "--enable-unsafe-swiftshader"]
  : [];
const browser = await launcher.launch({ args: launchArgs });
const context = await browser.newContext({ viewport: { width: VIEWPORTS[1].width, height: VIEWPORTS[1].height }, colorScheme: "dark" });

// Every page: the present shim (Chromium), the panic and rejection recorders, the frame watchdog, and the control.
await context.addInitScript({ path: fileURLToPath(new URL("present-shim.js", import.meta.url)) });
await context.addInitScript(() => {
  window.__panics = [];
  let handler;
  Object.defineProperty(window, "__principiaPanic", {
    configurable: true,
    get: () => (reason) => { window.__panics.push(String(reason)); handler?.(reason); },
    set: (f) => { handler = f; },
  });
  window.addEventListener("unhandledrejection", (e) => console.error(`unhandled rejection: ${e.reason}`));
  let last = performance.now();
  window.__gap = 0;
  const tick = (now) => {
    window.__gap = Math.max(window.__gap, now - last);
    last = now;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  window.__takeGap = () => { const gap = window.__gap; window.__gap = 0; return gap; };
});
if (controlName === "shader") {
  await context.addInitScript(() => {
    const create = GPUDevice.prototype.createShaderModule;
    GPUDevice.prototype.createShaderModule = function (descriptor) {
      return create.call(this, { ...descriptor, code: descriptor.code.replaceAll("bitcast<f32>(canonical_nan_bits)", "bitcast<f32>(CANONICAL_QNAN_BITS)") });
    };
  });
}
if (controlName === "no-webgpu") {
  await context.addInitScript(() => Object.defineProperty(Navigator.prototype, "gpu", { configurable: true, get: () => undefined }));
}
if (only === "memory") {
  // The bytes the app itself holds: `window.__held()`.
  await context.addInitScript(() => {
    if (typeof GPUDevice === "undefined") return;
    let gpu = 0;
    let heap = null;
    const count = (made, bytes) => {
      const destroy = made.destroy;
      let live = true;
      gpu += bytes;
      made.destroy = function () { if (live) gpu -= bytes; live = false; return destroy.call(this); };
      return made;
    };
    const { createBuffer, createTexture } = GPUDevice.prototype;
    GPUDevice.prototype.createBuffer = function (d) { return count(createBuffer.call(this, d), d.size); };
    // Four bytes a texel for every format: only a change is read.
    GPUDevice.prototype.createTexture = function (d) { const t = createTexture.call(this, d); return count(t, 4 * t.width * t.height * t.depthOrArrayLayers); };
    for (const name of ["instantiate", "instantiateStreaming"]) {
      const real = WebAssembly[name];
      WebAssembly[name] = async (...from) => {
        const result = await real.apply(WebAssembly, from);
        heap = (result.instance ?? result).exports.memory ?? heap;
        return result;
      };
    }
    window.__growHeap = (mb) => { const from = heap.buffer.byteLength; heap.grow(mb * 16); new Uint8Array(heap.buffer, from).fill(1); };
    window.__held = () => ({ heap: heap?.buffer.byteLength ?? 0, gpu });
  });
}
if (controlName === "unpaced") {
  await context.addInitScript(() => { GPUQueue.prototype.onSubmittedWorkDone = () => Promise.resolve(); });
}
if (only === "memory") {
  // After the control's script, so its frames are as heavy. The app asks once a frame whether its work is done.
  await context.addInitScript((size) => {
    if (typeof GPUDevice === "undefined") return;
    const bytes = new Uint8Array(size);
    const loads = new WeakMap();
    const { createBuffer } = GPUDevice.prototype;
    GPUDevice.prototype.createBuffer = function (d) {
      if (!loads.has(this.queue)) {
        const { COPY_SRC, COPY_DST } = GPUBufferUsage;
        const [from, to] = [COPY_SRC | COPY_DST, COPY_DST].map((usage) => createBuffer.call(this, { size, usage }));
        loads.set(this.queue, { device: this, from, to });
      }
      return createBuffer.call(this, d);
    };
    const { onSubmittedWorkDone } = GPUQueue.prototype;
    GPUQueue.prototype.onSubmittedWorkDone = function () {
      const load = loads.get(this);
      if (load) {
        this.writeBuffer(load.from, 0, bytes);
        // Don't leave the copy out: the browser holds a write's bytes only while unfinished work uses their buffer.
        const encoder = load.device.createCommandEncoder();
        encoder.copyBufferToBuffer(load.from, 0, load.to, 0, size);
        this.submit([encoder.finish()]);
      }
      return onSubmittedWorkDone.call(this);
    };
  }, FRAME_BYTES);
}
if (controlName === "blank") {
  await context.addInitScript(() => { window.__freeze = true; });
}
if (controlName === "not-square") {
  await context.addInitScript(() => {
    let value;
    Object.defineProperty(window, "__principiaField", {
      configurable: true,
      get: () => value,
      set: (v) => { value = v && [v[0], v[1], v[2] * 1.5, v[3]]; },
    });
  });
}
if (controlName === "interaction-error") {
  await context.addInitScript(() => addEventListener("pointerdown", () => { if (window.__interacting) console.error("control: a press went wrong"); }, true));
}
if (controlName === "interaction-blank") {
  await context.addInitScript(() => addEventListener("wheel", () => { window.__blankFigure?.(); window.__freeze = true; }, true));
}
if (controlName === "console-error" || controlName === "rejection" || controlName === "panic" || controlName === "hang") {
  await context.addInitScript((name) => {
    addEventListener("DOMContentLoaded", () => setTimeout(() => {
      if (name === "console-error") console.error("control: the page logged an error");
      if (name === "rejection") Promise.reject(new Error("control: nothing catches this"));
      if (name === "panic") window.__principiaPanic("control: the app panicked");
      if (name === "hang") { const end = performance.now() + 7000; while (performance.now() < end); }
    }, 1000));
  }, controlName);
}

const page = await context.newPage();
let phase = "load";
const loggedOnce = new Set();
page.on("console", (message) => {
  const text = message.text();
  const kind = message.type();
  if (kind !== "error" && kind !== "warning") return;
  // A failed request is the requests check's, with its URL; the console's line for it adds nothing.
  if (/Failed to load resource|Load failed|due to access control/.test(text) && !/unhandled rejection/.test(text)) return;
  const check = kind === "warning" ? "webgpu" : phase === "load" ? "console" : "interaction";
  if (!loggedOnce.has(text)) { loggedOnce.add(text); fail(check, `${phase}: ${text}`); }
});
page.on("pageerror", (error) => fail(phase === "load" ? "console" : "interaction", `${phase}: ${error}`));
// A reload by the service worker's first install aborts the first document's requests: only the last document's count.
let ownFailures = [];
page.on("framenavigated", (frame) => { if (frame === page.mainFrame()) ownFailures = []; });
page.on("requestfailed", (request) => {
  if (request.url().startsWith(origin)) ownFailures.push(`${request.url().slice(origin.length)}: ${request.failure()?.errorText}`);
});
page.on("response", (response) => {
  if (response.url().startsWith(origin) && response.status() >= 400) ownFailures.push(`${response.url().slice(origin.length)}: ${response.status()}`);
});

const started = Date.now();
await page.goto(`${origin}/`);

const state = () => page.evaluate(() => ({
  loading: !!document.getElementById("loading"),
  failed: document.getElementById("failed")?.textContent ?? null,
  field: window.__principiaField ?? null,
  frames: window.__frames ?? 0,
  hasGpu: !!navigator.gpu,
  panics: window.__panics ?? [],
  lost: window.__lost?.() ?? null,
  gap: window.__takeGap?.() ?? 0,
})).catch(() => null);

// The share of the figure's square that is not black, read back from the app's own frames.
const litShare = (field) => page.evaluate(async ([x, y, side]) => {
  const read = await window.__readback?.();
  if (!read) return { lit: 0 };
  const image = new Image();
  image.src = read.png;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(side));
  canvas.height = canvas.width;
  const context = canvas.getContext("2d");
  context.drawImage(image, Math.round(x), Math.round(y), canvas.width, canvas.height, 0, 0, canvas.width, canvas.height);
  const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
  let lit = 0;
  for (let i = 0; i < data.length; i += 4) if (Math.max(data[i], data[i + 1], data[i + 2]) > 40) lit++;
  return { lit: lit / (data.length / 4), png: read.png };
}, field).catch(() => ({ lit: 0 }));

const note = [];
let maxGap = 0;
const watch = (s) => {
  if (!s) return;
  maxGap = Math.max(maxGap, s.gap);
  if (s.gap > WATCHDOG_MS) fail("watchdog", `no animation frame for ${Math.round(s.gap)} ms`);
  for (const panic of s.panics) fail("panic", panic);
  if (s.lost) fail("webgpu", `the device was lost: ${s.lost}`);
};

// ---- load: until the loading screen is gone, or the page has said why it will not be ----
let s = null;
let loadMs = null;
let done = false;
while (Date.now() - started < loadLimit + 1000 && failures.length === 0) {
  await page.waitForTimeout(250);
  s = await state();
  watch(s);
  if (s && (s.failed || (!s.loading && s.field))) {
    done = true;
    break;
  }
}
loadMs = Date.now() - started;
// A late error or a control's trigger still counts: the page is watched a little past its load.
await page.waitForTimeout(DWELL_MS);
watch(await state());
if (failures.length === 0 && (!done || loadMs > loadLimit + 250)) {
  fail("loading", `the loading screen ${done ? "went" : "was still up"} after ${loadMs} ms (limit ${loadLimit} ms)`);
}
s = (await state()) ?? s;
if (s?.failed?.startsWith("The skeleton could not start")) fail("start", s.failed);
for (const failure of ownFailures) fail("requests", failure);

// ---- the membrane: the two workers of the built site, over each transport ----
async function membrane(isolated) {
  return page.evaluate(async ({ isolated, limit }) => {
    const { openInput } = await import("./input.js");
    const { openEngine } = await import("./membrane.js");
    const { openInspector } = await import("./inspector.js");
    const scope = {
      crossOriginIsolated: isolated && crossOriginIsolated,
      SharedArrayBuffer: globalThis.SharedArrayBuffer,
      requestAnimationFrame: (f) => requestAnimationFrame(f),
      Worker,
    };
    const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
    const until = Date.now() + limit;
    let failed = null;
    const within = async (ready, what) => {
      while (!ready()) {
        if (failed) throw new Error(failed);
        if (Date.now() > until) throw new Error(`${what} never came`);
        await frame();
      }
    };
    const worker = new Worker("timed-worker.js", { type: "module" });
    let inspector = null;
    try {
      const input = openInput(worker, scope);
      const came = [];
      const posted = [];
      worker.addEventListener("message", ({ data }) => { if (data.type === "snapshot") posted.push(data.at); });
      const refusals = [];
      const onFailed = (reason) => { failed = reason; };
      const engine = openEngine(worker, input, {
        onSnapshot: (text) => came.push({ bytes: text.length, update: JSON.parse(text) }),
        onRefused: (reason) => refusals.push(reason),
        onFailed,
      });
      const shown = () => came.at(-1)?.update.snapshot.render.playhead.t;
      await within(() => came.length, "a first snapshot");
      for (let t = 1; t <= 20; t++) {
        input.pointer(t, t, true);
        input.add({ panX: 1 });
        engine.setField(JSON.stringify({ SetField: { edit: { Render: { Playhead: { t } } }, no_history: true } }));
        await frame();
      }
      await within(() => shown() === 20, "the snapshot of the last edit");
      const axis = (name) => ({ time_vertical: true, ic_axis: name, t_lo: 0, t_hi: 1, log: false, rows: 1 });
      const setAxis = (value) => engine.setField(JSON.stringify({ SetField: { edit: { Render: { TimeAxis: value } }, no_history: true } }));
      setAxis(axis("x".repeat(600_000)));
      await within(() => refusals.length, "the refusal of a state too large");
      setAxis(null);
      await within(() => came.at(-1).update.calls === 22, "a snapshot after the refusal");
      const since = posted.slice(1).map((at, i) => at - posted[i]);
      const { sim } = came.at(-1).update.snapshot;
      let answer = null;
      const asked = performance.now();
      inspector = openInspector({ onAnswer: (text) => { answer = JSON.parse(text); }, onFailed, scope });
      window.__takeGap();
      inspector.ask((id) => JSON.stringify({ id, sim, size: [16, 16], texel: [5, 9], budget: null, gap: 0.002, view: [0, 0, 1, 1] }));
      await within(() => answer, "the inspector's answer");
      const gap = window.__takeGap();
      if (failed) throw new Error(failed);
      return {
        transport: input.transport,
        calls: came.at(-1).update.calls,
        refusals: refusals.length,
        least: Math.min(...since),
        posts: posted.map((at) => (at - posted[0]).toFixed(1)).join(", "),
        bytes: Math.max(...came.map((s) => s.bytes)),
        complete: answer.result.Ok?.complete ?? answer.result.Err,
        inspectMs: performance.now() - asked,
        gap,
      };
    } finally {
      worker.terminate();
      inspector?.close();
    }
  }, { isolated, limit: controlName ? MEMBRANE_CONTROL_MS : MEMBRANE_MS });
}
async function checkMembrane() {
  for (const isolated of controlName ? [true] : [true, false]) {
    try {
      const m = await membrane(isolated);
      const want = isolated ? "shared" : "posted";
      if (m.transport !== want) fail("membrane", `the page chose the ${m.transport} transport, not ${want}`);
      if (m.calls !== 22) fail("membrane", `${want}: the engine took ${m.calls} edits, not 22`);
      if (m.refusals !== 1) fail("membrane", `${want}: ${m.refusals} refusals said, not 1`);
      const posts = m.least < SNAPSHOT_PERIOD_MS ? ` (posted at ${m.posts} ms)` : "";
      if (m.least < SNAPSHOT_GAP_MS) fail("membrane", `${want}: two snapshots posted ${m.least.toFixed(1)} ms apart${posts}`);
      if (m.complete !== true) fail("membrane", `${want}: the inspector's trace: ${m.complete}`);
      if (m.gap > MEMBRANE_GAP_MS) fail("membrane", `${want}: no animation frame for ${Math.round(m.gap)} ms while the inspector ran`);
      note.push(`membrane, ${want}: snapshots posted ${m.least.toFixed(0)} ms apart at least${posts}, ${m.bytes} bytes at most; the inspector answered in ${Math.round(m.inspectMs)} ms, largest frame gap ${Math.round(m.gap)} ms`);
    } catch (e) {
      fail("membrane", `${isolated ? "shared" : "posted"}: ${e.message}`);
    }
  }
}
if (failures.length === 0 && !only && (!control || control.check === "membrane")) await checkMembrane();

// The resident memory of every process this one started, by Chromium's process type, in MB.
function memory() {
  const rows = execFileSync("ps", ["-axo", "pid=,ppid=,rss=,args="], { encoding: "utf8", maxBuffer: 1 << 26 }).trim().split("\n")
    .map((line) => line.match(/^\s*(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/).slice(1))
    .map(([pid, parent, kb, args]) => ({ pid: Number(pid), parent: Number(parent), mb: Number(kb) / 1024, type: args.match(/--type=([\w-]+)/)?.[1] ?? "browser" }));
  const started = new Set([process.pid]);
  for (let size = 0; size < started.size; ) {
    size = started.size;
    for (const row of rows) if (started.has(row.parent)) started.add(row.pid);
  }
  const by = { total: 0 };
  for (const { pid, mb, type } of rows) {
    if (!started.has(pid) || pid === process.pid) continue;
    by[type] = (by[type] ?? 0) + mb;
    by.total += mb;
  }
  return by;
}
async function checkMemory() {
  const samples = [];
  const held = [];
  const median = (values) => [...values].sort((a, b) => a - b)[1];
  // Read on both sides of each sample: read once, a change beside the sample would be laid to the wrong interval.
  const hold = () => page.evaluate(() => JSON.stringify(window.__held()));
  const changes = () => held.map((h, i) => i > 0 && h.after !== held[i - 1].before);
  const growth = () => {
    const changed = changes();
    const leave = changed.filter(Boolean).length <= (samples.length - 1) / 3;
    let left = 0;
    const totals = samples.map((m, i) => {
      if (leave && changed[i]) left += m.total - samples[i - 1].total;
      return m.total - left;
    });
    const threes = totals.slice(2).map((_, i) => median(totals.slice(i, i + 3)));
    let lowest = Infinity;
    return Math.max(0, ...threes.map((at) => at - (lowest = Math.min(lowest, at))));
  };
  const frames = async () => (await state())?.frames ?? 0;
  const framesBefore = await frames();
  let framesHalfway = null;
  const holds = (i) => { const h = JSON.parse(held[i].after); return { heap: h.heap / 1048576, gpu: h.gpu / 1048576 }; };
  const over = () => held.some((_, i) => holds(i).heap + holds(i).gpu > HELD_LIMIT_MB);
  const begun = Date.now();
  while (Date.now() - begun < IDLE_MS && !over() && !(samples.length >= 3 && growth() > MEMORY_RUNAWAY_MB)) {
    if (framesHalfway === null && Date.now() - begun > IDLE_MS / 2) framesHalfway = await frames();
    if (controlName === "heap-steps") await page.evaluate(() => window.__growHeap(200));
    const before = await hold();
    samples.push(memory());
    held.push({ before, after: await hold() });
    await page.waitForTimeout(SAMPLE_MS);
  }
  const now = await state();
  watch(now);
  const seconds = Math.round((Date.now() - begun) / 1000);
  const parts = Object.keys(samples.at(-1)).map((of) => `${of} ${Math.round(samples[0][of] ?? 0)} to ${Math.round(samples.at(-1)[of])}`);
  const said = `${Math.round(growth())} MB over the lowest at most, ${seconds} s idle (limit ${MEMORY_LIMIT_MB}), ${(now?.frames ?? 0) - framesBefore} frames; in MB: ${parts.join(", ")}`;
  note.push(`memory: ${said}`);
  const took = (i) => ` [heap ${Math.round(holds(i).heap)}, GPU ${Math.round(holds(i).gpu)}]`;
  const changed = changes();
  note.push(`memory, every ${SAMPLE_MS / 1000} s, in MB, with what the app holds where it changed: ${samples.map((m, i) => `${Math.round(m.total)}${i === 0 || changed[i] ? took(i) : ""}`).join(" ")}`);
  if (holds(held.length - 1).heap === 0) fail("unseen", "the app's heap was never seen, so its own allocations were not counted");
  if (growth() > MEMORY_LIMIT_MB) fail("memory", said);
  if (over()) fail("held", `the app itself holds${took(held.length - 1)} MB, over ${HELD_LIMIT_MB}`);
  if (failures.length > 0) return;
  // The field still computes, so a page that draws nothing has stopped, and its memory says nothing.
  if (samples.length < LEAST_SAMPLES) fail("watchdog", `only ${samples.length} samples in the idle minute`);
  if (framesHalfway === null || now?.frames <= framesHalfway) fail("watchdog", `no frame drawn in the idle minute's second half: ${said}`);
}

const shots = [];
async function shoot(name, png) {
  if (!shotsDir) return;
  await mkdir(shotsDir, { recursive: true });
  const file = join(shotsDir, `${browserName}-${name}.png`);
  await writeFile(file, png ? Buffer.from(png.split(",")[1], "base64") : await page.screenshot());
  shots.push(file);
}

if (failures.length === 0 && s?.hasGpu === false) {
  // No WebGPU: the page's one line, and nothing else.
  if (browserName === "chromium") fail("webgpu", "Chromium has no WebGPU: the refusal label is allowed only where the browser cannot have it (WebKit on Linux)");
  if (s.failed !== "Needs WebGPU") fail("start", `with no WebGPU the page says ${JSON.stringify(s.failed)}, not "Needs WebGPU"`);
  for (const view of VIEWPORTS) {
    await page.setViewportSize({ width: view.width, height: view.height });
    await page.waitForTimeout(300);
    await shoot(view.name);
  }
  note.push("no WebGPU: the page ended on its Needs WebGPU line");
} else if (failures.length === 0) {
  if (controlName === "device-lost") {
    await page.evaluate(() => window.__destroyDevice());
    await page.waitForTimeout(1500);
    watch(await state());
  }
  // The device check's note, up on a software renderer, holds the app still until it is answered: OK, under the
  // window's centre.
  await page.mouse.click(VIEWPORTS[1].width / 2 - 90, VIEWPORTS[1].height / 2 + 53);
  await page.waitForTimeout(1500);
  if (only === "memory") await checkMemory();
  // ---- the field, at three window shapes ----
  const measureField = async (label) => {
    let field = null;
    let result = { lit: 0 };
    const deadline = Date.now() + SETTLE_MS;
    do {
      await page.waitForTimeout(700);
      const now = await state();
      watch(now);
      field = now?.field ?? null;
      if (field) result = await litShare(field);
    } while (Date.now() < deadline && (!field || result.lit < MIN_LIT) && failures.length === 0);
    return { field, ...result };
  };
  for (const view of only ? [] : VIEWPORTS) {
    if (failures.length) break;
    await page.setViewportSize({ width: view.width, height: view.height });
    const measured = await measureField(view.name);
    if (!measured.field) fail("blank", `${view.name}: the app published no field square`);
    else {
      const [x, y, w, h] = measured.field;
      if (Math.abs(w - h) > SQUARE_PX) fail("square", `${view.name}: the field is ${w.toFixed(1)} × ${h.toFixed(1)} px`);
      if (w < MIN_SIDE_PX) fail("square", `${view.name}: the field is only ${w.toFixed(1)} px wide`);
      if (x < 0 || y < 0 || x + w > view.width + SQUARE_PX || y + h > view.height + SQUARE_PX) fail("square", `${view.name}: the field leaves the window`);
      if (measured.lit < MIN_LIT) fail("blank", `${view.name}: ${(100 * measured.lit).toFixed(0)}% of the figure's square is lit, under ${100 * MIN_LIT}%`);
      note.push(`${view.name}: field ${w.toFixed(1)} × ${h.toFixed(1)} px, ${(100 * measured.lit).toFixed(0)}% lit`);
    }
    if (measured.png) await shoot(view.name, measured.png);
  }

  // ---- the scripted pass, at 1920 × 1080 ----
  if (failures.length === 0 && !only) {
    await page.setViewportSize({ width: VIEWPORTS[1].width, height: VIEWPORTS[1].height });
    await page.waitForTimeout(1500);
    phase = "interaction";
    await page.evaluate(() => { window.__interacting = true; });
    const mouse = page.mouse;
    const keyboard = page.keyboard;
    const centre = async () => {
      const f = (await state())?.field ?? [660, 140, 800, 800];
      return { x: f[0] + f[2] / 2, y: f[1] + f[3] / 2, w: f[2] };
    };
    const STEPS = [
      ["pan", async () => { const c = await centre(); await mouse.move(c.x, c.y); await mouse.down(); await mouse.move(c.x + 80, c.y + 40, { steps: 8 }); await mouse.up(); }],
      ["wheel zoom", async () => { const c = await centre(); await mouse.move(c.x, c.y); await mouse.wheel(0, -300); }],
      ["key zoom", async () => { const c = await centre(); await mouse.move(c.x, c.y); await keyboard.press("="); await keyboard.press("-"); }],
      ["hover", async () => { const c = await centre(); await mouse.move(c.x - 60, c.y - 60, { steps: 4 }); await mouse.move(c.x + 60, c.y + 60, { steps: 4 }); }],
      // The positions are the default layout's at 1920 × 1080: the top bar's Overlays menu, one of its contour sets, the
      // Stain page's tab, its library's filter, and the first row the filter leaves. The stain is one coloured by the
      // outcome alone: until the engine's own field lands the figure holds nothing else, and any other stain is dark.
      ["overlays menu", async () => { await mouse.click(231, 17); }],
      ["line set toggle", async () => { await mouse.click(241, 439); await keyboard.press("Escape"); }],
      ["stain preset", async () => { await mouse.click(597, 17); await page.waitForTimeout(800); await mouse.click(120, 81); await page.waitForTimeout(300); await keyboard.type("who escapes"); await page.waitForTimeout(800); await mouse.click(120, 136); await page.waitForTimeout(1500); await mouse.click(545, 17); }],
    ];
    for (const [name, run] of STEPS) {
      const before = failures.length;
      const framesBefore = (await state())?.frames ?? 0;
      await run().catch((e) => fail("interaction", `${name}: ${e.message}`));
      await page.waitForTimeout(1500);
      const now = await state();
      watch(now);
      const after = await measureField(name);
      if (now && now.frames <= framesBefore) fail("interaction", `${name}: the animation frames stopped`);
      if (after.lit < MIN_LIT) fail("interaction", `${name}: ${(100 * after.lit).toFixed(0)}% of the figure's square is lit, under ${100 * MIN_LIT}%`);
      for (const failure of ownFailures) fail("interaction", `${name}: ${failure}`);
      note.push(`${name}: ${failures.length === before ? "ok" : "FAILED"}, ${(100 * after.lit).toFixed(0)}% lit`);
      if (failures.length > before) break;
    }
  }
}

if (control?.webgpu && s?.hasGpu === false) {
  console.log(`control ${controlName}: needs WebGPU, which this browser lacks: skipped`);
  await browser.close();
  server.close();
  process.exit(0);
}
await browser.close();
server.close();

console.log(`${browserName}: loaded in ${loadMs} ms (limit ${loadLimit}); largest gap between frames ${Math.round(maxGap)} ms (limit ${WATCHDOG_MS}); ${failures.length} failures`);
for (const line of note) console.log(`  ${line}`);
if (shots.length) console.log(`  shots: ${shots.join(", ")}`);
if (control) {
  const caught = failures.filter((f) => f.check === control.check || (control.check === "console" && f.check === "console"));
  if (caught.length === 0) {
    console.error(`the control ${controlName} (${control.note}) was not caught by the ${control.check} check; it saw: ${failures.map((f) => f.check).join(", ") || "nothing"}`);
    process.exit(1);
  }
  console.log(`the control ${controlName} (${control.note}) failed the ${control.check} check as it must: ${caught[0].text}`);
  process.exit(0);
}
if (failures.length) {
  for (const f of failures) console.error(`[${f.check}] ${f.text}`);
  process.exit(1);
}
