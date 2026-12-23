// Renders the sounds of the Listen demo (docs/gui/reference/trace/trace_sound.html) with the demo's own code on an
// OfflineAudioContext, and writes them as raw interleaved stereo f32 at 48 kHz, one file a scenario:
//
//   node scripts/listen_demo/render.mjs <out dir>
//
// `cargo test -p gui listen_demo` compares the app's graph with their measurements, fixtures/listen/demo.json, which
// `LISTEN_DEMO_RENDERS=<out dir>` makes it write anew. The scenarios here and in the test are the same list.
// Playwright is taken from the global installation or NODE_PATH.
import { createRequire } from "node:module";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const { chromium } = require("playwright");
const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const html = readFileSync(join(root, "docs/gui/reference/trace/trace_sound.html"), "utf8");
const cut = (from, to) => {
  const a = html.indexOf(from), b = html.indexOf(to, a);
  if (a < 0 || b < 0) throw new Error(`the demo has no ${JSON.stringify(from)}`);
  return html.slice(a, b);
};
// The instruments and makeVoice; the bank; the follow track; the effects and the event sounds.
const demo = [
  cut("const INSTRUMENTS", "// loudness: follows"),
  cut("function makeBank", "// ---- the hooks"),
  cut("const NV = 32", "// ---- display"),
  cut("const BODY_PAN", "// ---- the physical quantities"),
  cut("function oneShot", "const EV_OPT"),
].join("\n");

const page = `(async () => {
  // Scenes through the chain begin here, at frame 12032: the compressor starts closed and opens in a few milliseconds.
  const RATE = 48000, BEGIN = 0.25, out = {};
  // The graph's own noise (listen/graph/dsp.rs), so a noisy sound is compared sample for sample.
  const stream = (seed) => { let s = seed >>> 0; return () => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s / 4294967296; }; };
  const setTimeout = () => 0, clearInterval = () => 0;
  async function render(name, seconds, options, script) {
    const C = new OfflineAudioContext(2, RATE * seconds, RATE);
    const values = { sinst: "sine", schan: "wind", svol: "1", sev: "0.8", ...options };
    const demo = new Function("C", "val", "Math", "setTimeout", "clearInterval", \`
      const SND = { ctx: C, master: C.createGain(), banks: [], on: true, fx: null, trk: null };
      const shapeLoud = (level) => level;
      ${"${DEMO}"}
      return { SND, INSTRUMENTS, makeVoice, crossfadeTo, trackTo, trackSilence, ensureFx, crushCurve, noiseSource, SFX };
    \`);
    const M = Object.create(Math); for (const k of Object.getOwnPropertyNames(Math)) M[k] = Math[k];
    const seeded = (seed, f) => { const keep = M.random; M.random = stream(seed); f(); M.random = keep; };
    M.random = stream(0x2545f491);
    const d = demo(C, (id) => values[id], M, setTimeout, clearInterval);
    seeded(0x9e3779b9, () => d.noiseSource(C));
    seeded(0x7f4a7c15, () => d.ensureFx());
    script(C, d);
    const b = await C.startRendering(), x = new Float32Array(b.length * 2);
    for (let c = 0; c < 2; c++) { const y = b.getChannelData(c); for (let i = 0; i < y.length; i++) x[2 * i + c] = y[i]; }
    let s = ""; const u = new Uint8Array(x.buffer); for (let i = 0; i < u.length; i += 32768) s += String.fromCharCode(...u.subarray(i, i + 32768));
    out[name] = btoa(s);
  }
  const at = (C, t, f) => C.suspend(t).then(() => { f(); C.resume(); });
  const chord = { scale: 1, loud: 0.8, pk: { L: [{ f: 220, a: 1 }, { f: 330, a: 0.5 }], R: [{ f: 440, a: 0.7 }], M: [] } };
  // A chord too quiet to hear, from 0: it starts the shared slow oscillators, and with no voice at all the demo's chain is
  // mono and an event plays in the left ear only.
  const quietly = (d) => d.crossfadeTo({ ...chord, loud: 1e-6 }, 140);
  // Chromium reads the frequency of an oscillator that starts inside a render quantum from the quantum's start, before it
  // was set, so the event tones' first 16 frames would be at the default 440 Hz.
  const steady = (C) => { const make = C.createOscillator.bind(C); C.createOscillator = () => { const o = make(), f = o.frequency, set = f.setValueAtTime.bind(f);
    f.setValueAtTime = (v, t) => { f.value = v; return set(v, t); }; return o; }; };
  const ids = []; await render("none", 1, {}, (C, d) => ids.push(...Object.keys(d.INSTRUMENTS))); delete out.none;
  // One voice of each instrument straight to the output, no effect on it.
  const all = [], also = (...scene) => all.push(render(...scene));
  for (const id of ids) also("voice_" + id, 2, { sinst: id }, (C, d) => {
    d.SND.fx = null; const v = d.makeVoice(C, d.INSTRUMENTS[id], C.destination);
    v.setF(220, 0, 0, true); v.setPan(0, 0, 0.001); if (v.struck) v.strike(0.2, 0); else v.setG(0.2, 0, 0.01); });
  // The chord, cross-faded to another after a second, through the chain with the reverb's wet at 0.4 and the width at 1.5.
  also("chord", 3, { sinst: "organ" }, (C, d) => {
    const fx = d.ensureFx(), w = 1.5; fx.wet.gain.value = 0.4; fx.ll.gain.value = fx.rr.gain.value = (1 + w) / 2; fx.lr.gain.value = fx.rl.gain.value = (1 - w) / 2;
    quietly(d); at(C, BEGIN, () => d.crossfadeTo(chord, 140));
    at(C, 1.25, () => d.crossfadeTo({ ...chord, loud: 0.5, pk: { L: [{ f: 262, a: 1 }], R: [{ f: 392, a: 1 }], M: [] } }, 140)); });
  // The follow track: a line drifting under a semitone a frame, one that leaves and a new one.
  also("track", 3, { sinst: "strings" }, (C, d) => {
    quietly(d); for (let i = 0; i < 45; i++) { const t = BEGIN + i * 0.06; const go = () => d.trackTo({ rms: 0.8, P: [{ f: 220 * 2 ** (i / 45), a: 1, pan: -0.5 }, { f: i < 22 ? 500 : 900, a: 0.5, pan: 0.7 }] });
      at(C, t, go); } });
  // The bit-crush at 4 bits.
  also("crush", 1, {}, (C, d) => { d.ensureFx().crush.curve = d.crushCurve(4); at(C, BEGIN, () => d.crossfadeTo(chord, 30)); });
  const shots = { close: ["close", { i: 0, j: 1, depth: 0.6 }], tom: ["collision", { pair: "01" }], snare: ["collision", { pair: "02" }], rim: ["collision", { pair: "12" }],
    crash: ["collision", { pair: "triple" }], escape: ["escape", { body: 2 }], ejection: ["escape", { body: "triple" }], tick: ["syzygy", { body: 0 }] };
  for (const [name, [kind, e]] of Object.entries(shots)) also("event_" + name, 2, {}, (C, d) => {
    quietly(d); steady(C); at(C, BEGIN, () => d.SFX[kind](e)); });
  await Promise.all(all);
  return out;
})()`.replace("${DEMO}", () => demo.replace(/\\/g, "\\\\").replace(/`/g, "\\`").replace(/\$\{/g, "\\${"));

const dir = process.argv[2];
if (!dir) throw new Error("usage: render.mjs <out dir>");
mkdirSync(dir, { recursive: true });
const browser = await chromium.launch();
try {
  const tab = await browser.newPage();
  const sounds = await tab.evaluate(page);
  for (const [name, b] of Object.entries(sounds)) writeFileSync(join(dir, `${name}.f32`), Buffer.from(b, "base64"));
  console.log(`${Object.keys(sounds).length} sounds in ${dir}, Chromium ${browser.version()}`);
} finally {
  await browser.close();
}
