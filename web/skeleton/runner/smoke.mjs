// The browser smoke test: `node smoke.mjs <site directory> [--control | --control-prefetch] [--shots <prefix>]`.
//
// Serves the built site as Pages does (no isolation headers: coi-serviceworker supplies them), opens it in headless
// Chromium on its software WebGPU, and holds the page to what it must do:
//   - no console error, uncaught error or WebGPU validation message (a shader the browser refuses is one);
//   - the loading screen is gone, which only the app's first frame does;
//   - no request for a GPU module (`spirv/`): the page fetches a variant's module only when that variant is selected,
//     and this run selects none;
//   - the figure holds the field: the pixels in the figure rectangle take at least MIN_COLOURS distinct colours (a
//     black or flat figure takes one), read back from the app's own frames.
// `--control` makes the stain's NaN a bitcast of a constant, which the browser's compiler refuses, and passes only if
// the run then fails: the check can fail.
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { readFile, writeFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const MIN_COLOURS = 4;
const TIMEOUT_MS = 120_000;
// The figure's rectangle at the 1280 × 800 window of this test, clear of the panels around it.
const FIGURE = { x: 340, y: 50, w: 600, h: 530 };
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".wgsl": "text/plain", ".png": "image/png", ".ico": "image/x-icon", ".webmanifest": "application/manifest+json" };

const args = process.argv.slice(2);
const site = args.find((a) => !a.startsWith("--") && args[args.indexOf(a) - 1] !== "--shots");
const prefetch = args.includes("--control-prefetch");
const shaderControl = args.includes("--control");
const control = shaderControl || prefetch;
const shots = args.includes("--shots") ? args[args.indexOf("--shots") + 1] : null;
if (!site) throw new Error("usage: node smoke.mjs <site directory> [--control | --control-prefetch] [--shots <prefix>]");

const { chromium } = await import("@playwright/test").catch(() => createRequire(import.meta.url)("playwright"));

const server = createServer(async (request, response) => {
  const path = normalize(new URL(request.url, "http://localhost").pathname);
  try {
    const body = await readFile(join(site, path.endsWith("/") ? `${path}index.html` : path));
    response.writeHead(200, { "Content-Type": TYPES[extname(path.endsWith("/") ? "i.html" : path)] ?? "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(404);
    response.end();
  }
}).listen(0, "127.0.0.1");
await new Promise((resolve) => server.once("listening", resolve));
const url = `http://localhost:${server.address().port}/`;

// What a page logs that a working one does not: errors, and the browser's WebGPU validation messages (warnings).
const problems = [];
const browser = await chromium.launch({
  args: [
    "--enable-unsafe-webgpu", "--enable-features=Vulkan,WebGPU", "--use-angle=swiftshader", "--use-webgpu-adapter=swiftshader",
    "--ignore-gpu-blocklist", "--enable-unsafe-swiftshader",
  ],
});
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: "dark" });
await context.addInitScript({ path: fileURLToPath(new URL("present-shim.js", import.meta.url)) });
if (shaderControl) {
  await context.addInitScript(() => {
    const create = GPUDevice.prototype.createShaderModule;
    GPUDevice.prototype.createShaderModule = function (descriptor) {
      return create.call(this, { ...descriptor, code: descriptor.code.replaceAll("bitcast<f32>(canonical_nan_bits)", "bitcast<f32>(CANONICAL_QNAN_BITS)") });
    };
  });
}
const page = await context.newPage();
page.on("console", (message) => {
  if (["error", "warning"].includes(message.type()) && !/Failed to load resource/.test(message.text())) problems.push(message.text().slice(0, 300));
});
const modules = [];
page.on("request", (request) => {
  if (new URL(request.url()).pathname.startsWith("/spirv/")) modules.push(request.url());
});
page.on("pageerror", (error) => problems.push(String(error).slice(0, 300)));
await page.goto(url);
// The control's page fetches a module nobody selected.
if (prefetch) await page.evaluate(() => fetch("/spirv/survey.wgsl").catch(() => null));

let result = { colours: 0, loading: true };
const deadline = Date.now() + TIMEOUT_MS;
while (Date.now() < deadline && problems.length === 0) {
  await page.waitForTimeout(2000);
  result = await page
    .evaluate(async (figure) => {
      const read = await window.__readback?.();
      if (!read) return { colours: 0, loading: !!document.getElementById("loading") };
      const image = new Image();
      image.src = read.png;
      await image.decode();
      const canvas = document.createElement("canvas");
      canvas.width = figure.w;
      canvas.height = figure.h;
      const context = canvas.getContext("2d");
      context.drawImage(image, figure.x, figure.y, figure.w, figure.h, 0, 0, figure.w, figure.h);
      const { data } = context.getImageData(0, 0, figure.w, figure.h);
      const seen = new Set();
      for (let i = 0; i < data.length; i += 4) seen.add(((data[i] >> 4) << 8) | ((data[i + 1] >> 4) << 4) | (data[i + 2] >> 4));
      return { colours: seen.size, loading: !!document.getElementById("loading"), png: read.png };
    }, FIGURE)
    .catch(() => ({ colours: 0, loading: true }));
  if (result.colours >= MIN_COLOURS && !result.loading) break;
}
if (shots && result.png) await writeFile(`${shots}.png`, Buffer.from(result.png.split(",")[1], "base64"));
await browser.close();
server.close();

const failures = [];
if (modules.length) failures.push(`the page fetched a GPU module before one was selected: ${modules[0]}`);
if (problems.length) failures.push(`the page logged: ${problems[0]}`);
if (result.loading) failures.push("the loading screen never went: no first frame");
if (result.colours < MIN_COLOURS) failures.push(`the figure holds ${result.colours} colours, fewer than ${MIN_COLOURS}`);
console.log(`colours in the figure: ${result.colours} (need ${MIN_COLOURS}); loading screen gone: ${!result.loading}; logged: ${problems.length}`);
if (control) {
  if (failures.length === 0 || (prefetch && modules.length === 0)) {
    console.error("the control passed: the smoke test cannot fail");
    process.exit(1);
  }
  console.log(`the control failed as it must: ${failures.join("; ")}`);
  process.exit(0);
}
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
