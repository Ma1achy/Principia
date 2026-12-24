// Renders the brand's animated mark to one PNG per frame, with the brand's own script (`PrincipiaMark[..].svgAt`), for
// `pack.py`: `node frames.mjs <light|dark> <frames> <out directory> [stroke weight]`. Frame `i` shows the mark at `6 + i * 36 / frames`
// seconds, so the frames cover the brand's whole 36-second loop. Each is drawn at twice the atlas's size, which `pack.py`
// averages down. Needs Playwright with Chromium (`web/skeleton/runner` has it: `npm ci` there).
import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const [variant, count, out, weight = "1"] = process.argv.slice(2);
if (!["light", "dark"].includes(variant) || !Number(count) || !out || !Number(weight)) {
  throw new Error("usage: node frames.mjs <light|dark> <frames> <out directory> [stroke weight]");
}
const SIDE = 192;
const LOOP_SECONDS = 36;
const FIRST_SECONDS = 6;
const root = fileURLToPath(new URL("../..", import.meta.url));
const require = createRequire(join(root, "web/skeleton/runner/"));
const { chromium } = (() => {
  try {
    return require("@playwright/test");
  } catch {
    return require("playwright");
  }
})();

mkdirSync(out, { recursive: true });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: SIDE, height: SIDE } });
await page.setContent('<body style="margin:0;background:transparent"><div id="m" style="line-height:0"></div></body>');
await page.addScriptTag({ path: join(root, `brand/code/web/principia-icon-${variant}.js`) });
for (let i = 0; i < Number(count); i++) {
  const t = FIRST_SECONDS + (i * LOOP_SECONDS) / Number(count);
  await page.evaluate(([name, t, side, weight]) => {
    document.getElementById("m").innerHTML = PrincipiaMark[name].svgAt(t, { size: side, weight, transparent: true, backdrop: "transparent" });
  }, [`icon-${variant}`, t, SIDE, Number(weight)]);
  await page.screenshot({ path: join(out, `${String(i).padStart(4, "0")}.png`), omitBackground: true });
}
await browser.close();
