// What playback costs a landing in the built page: `node play.mjs <site directory> [--seconds <n>] [--shot <file>]
// [--json <file>] [--draw] [--walk]`. A measurement: it reports and never fails on a number.
//
// Serves the site, opens it in headless Chromium on its software WebGPU, restarts the playhead, plays, and reads
// `window.__principiaMarch` every animation frame. Reported: the wall time from each landing drawn to the next, its p50
// over the first and the last third of the landings after the first (the windows of `crates/gui/examples/play_measure.rs`),
// the jobs gone on and begun from 0, the marches dropped for memory, the marches kept with their bytes, the module's
// memory and the longest gap between two animation frames.
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { readFile, writeFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".png": "image/png", ".ico": "image/x-icon", ".webmanifest": "application/manifest+json" };
const args = process.argv.slice(2);
const option = (flag, or) => (args.includes(flag) ? args[args.indexOf(flag) + 1] : or);
const site = args[0];
if (!site || site.startsWith("--")) throw new Error("usage: node play.mjs <site directory> [--seconds <n>]");
const seconds = Number(option("--seconds", 60));
// The one window whose button places are known below.
const [width, height] = [1280, 800];

const server = createServer(async (request, response) => {
  const path = normalize(new URL(request.url, "http://localhost").pathname);
  const name = path.endsWith("/") ? "index.html" : path.slice(1);
  try {
    const body = await readFile(join(site, name));
    response.writeHead(200, { "Content-Type": TYPES[extname(name)] ?? "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(404);
    response.end();
  }
}).listen(0, "127.0.0.1");
await new Promise((resolve) => server.once("listening", resolve));

const playwright = await import("@playwright/test").catch(() => createRequire(import.meta.url)("playwright"));
const browser = await playwright.chromium.launch({
  args: ["--enable-unsafe-webgpu", "--enable-features=Vulkan,WebGPU", "--use-angle=swiftshader", "--use-webgpu-adapter=swiftshader", "--ignore-gpu-blocklist", "--enable-unsafe-swiftshader"],
});
const context = await browser.newContext({ viewport: { width, height }, colorScheme: "dark" });
await context.addInitScript({ path: fileURLToPath(new URL("present-shim.js", import.meta.url)) });
await context.addInitScript(() => {
  // The module's memory, which the page keeps to itself.
  for (const name of ["instantiate", "instantiateStreaming"]) {
    const real = WebAssembly[name];
    WebAssembly[name] = async (...given) => {
      const made = await real.apply(WebAssembly, given);
      window.__memory = (made.instance ?? made).exports.memory;
      return made;
    };
  }
  let last = performance.now();
  window.__log = [];
  window.__gap = 0;
  const tick = (now) => {
    window.__gap = Math.max(window.__gap, now - last);
    last = now;
    const march = window.__principiaMarch;
    if (march && (window.__log.at(-1)?.march[0] !== march[0])) window.__log.push({ at: now, march });
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
});
const page = await context.newPage();
page.on("pageerror", (error) => console.error(`page error: ${error}`));
await page.goto(`http://localhost:${server.address().port}/`);
await page.waitForFunction(() => !document.getElementById("loading") && window.__principiaField, null, { timeout: 90_000 });
await page.waitForTimeout(1000);
// The device check's note: OK.
await page.mouse.click(width / 2 - 90, height / 2 + 53);
await page.waitForTimeout(1500);

if (option("--shot")) {
  const png = await page.evaluate(async () => (await window.__readback()).png);
  await writeFile(option("--shot"), Buffer.from(png.split(",")[1], "base64"));
}
// The Time panel's buttons at the default layout: from the left 341 px restarts, 404 plays, 467 loops, 146 px above the
// window's foot.
const press = (x) => page.mouse.click(x, height - 146);
const RESTART = 341;
const PLAY = 404;

const read = () => page.evaluate(() => {
  const read = { log: window.__log, gap: window.__gap, march: window.__principiaMarch, memory: window.__memory?.buffer.byteLength ?? 0, frames: window.__frames };
  window.__log = [];
  window.__gap = 0;
  return read;
});
// Don't leave the software renderer drawing: it takes nine tenths of each frame, which a page on a GPU has for its march.
// The app runs the same frames; only its command buffers are dropped.
if (!args.includes("--draw")) await page.evaluate(() => { window.__freeze = true; });
await press(RESTART);
await page.waitForTimeout(500);
const before = await read();
await press(PLAY);
await page.waitForTimeout(1000 * seconds);
const after = await read();
await press(PLAY);

const p50 = (v) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] ?? NaN;
// A landing's time runs from its picture to the next one's, over the landings the playhead moved between them.
const steps = after.log.slice(1).map((l, i) => ({ to: l.march[0], ms: (l.at - after.log[i].at) / Math.max(1, l.march[0] - after.log[i].march[0]) })).filter((l) => l.to > 1);
const third = Math.floor(steps.length / 3);
const early = p50(steps.slice(0, third).map((l) => l.ms));
const late = p50(steps.slice(-third).map((l) => l.ms));
const [, continued, fromZero, landings, dropped] = after.march.map((v, i) => v - before.march[i]);
const [kept, bytes] = after.march.slice(5);
const mib = (b) => (b / 2 ** 20).toFixed(1);
console.log(`${steps.length} landings drawn in ${seconds} s, to landing ${after.march[0]}; ${after.frames - before.frames} frames`);
console.log(`a landing: p50 ${early.toFixed(0)} ms over the first third, ${late.toFixed(0)} ms over the last, growth ${(late / early).toFixed(2)}`);
console.log(`jobs gone on ${continued}, begun from 0 ${fromZero}; landings marched ${landings}; dropped for memory ${dropped}`);
console.log(`kept ${kept} marches, ${mib(bytes)} MiB (${mib(bytes / Math.max(1, kept))} each); the module's memory ${mib(after.memory)} MiB; longest gap between frames ${after.gap.toFixed(0)} ms`);

if (args.includes("--walk")) {
  // The transport after the play: paused, the landing drawn holds; a step back draws the landing 4 before it; played on
  // from there past the furthest landing, a kept march goes on; restarted, play goes forward again from the first
  // landings. A landing drawn before is the quad cache's and marches nothing, so only the step past them counts jobs.
  const settled = async (ready) => {
    for (let i = 0; i < 600; i++) {
      const { march } = await read();
      if (ready(march)) return march;
      await page.waitForTimeout(100);
    }
    return (await read()).march;
  };
  const say = (what, ok, march) => console.log(`${ok ? "PASS" : "UNEXPLAINED"} ${what}: landing ${march[0]}, gone on ${march[1]}, from 0 ${march[2]}`);
  await page.waitForTimeout(8000);
  const paused = (await read()).march;
  await page.waitForTimeout(3000);
  const held = (await read()).march;
  say("paused", held[0] === paused[0], held);
  await press(372);
  const back = await settled((m) => m[0] === Math.max(0, held[0] - 4));
  say("a step back", back[0] === Math.max(0, held[0] - 4), back);
  await press(PLAY);
  const on = await settled((m) => m[0] >= held[0] + 2);
  say("played on", on[0] >= held[0] + 2 && on[1] > back[1], on);
  await press(RESTART);
  const again = await settled((m) => m[0] > 0 && m[0] < on[0]);
  const further = await settled((m) => m[0] >= again[0] + 2 && m[0] <= on[0]);
  say("restarted", again[0] < on[0] && further[0] >= again[0] + 2, further);
}
if (option("--json")) await writeFile(option("--json"), JSON.stringify({ steps, before, after }));
await browser.close();
server.close();
