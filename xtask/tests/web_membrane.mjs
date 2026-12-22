// The page's end of the membrane on Node: `node web_membrane.mjs <directory of the scripts> <scenario>`. Exits non-zero,
// naming what failed. `web_membrane.rs` runs it.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [dir, scenario] = process.argv.slice(2);
const load = (file) => import(pathToFileURL(join(dir, file)).href);
const { CELLS, SCALE, chooseTransport, openInput } = await load("input.js");
const { openEngine } = await load("membrane.js");
const { openInspector } = await load("inspector.js");

function check(holds, what) {
  if (!holds) throw new Error(what);
}

// A page, isolated or not, whose animation frames are run by hand, and a worker that records what it is sent.
function page(isolated) {
  const frames = [];
  const workers = [];
  class Worker {
    posted = [];
    constructor() { workers.push(this); }
    postMessage(message, transfer) { this.posted.push({ ...message, transfer }); }
    terminate() {}
  }
  return {
    crossOriginIsolated: isolated,
    SharedArrayBuffer,
    requestAnimationFrame: (f) => frames.push(f),
    frame() { frames.splice(0).forEach((f) => f()); },
    Worker,
    workers,
  };
}

const at = (cells, name) => cells[CELLS.indexOf(name)];

function moves(isolated) {
  const scope = page(isolated);
  const worker = new scope.Worker();
  const input = openInput(worker, scope);
  const opening = worker.posted.splice(0);
  for (let i = 1; i <= 500; i++) input.pointer(i, -i / 2, true, 1);
  scope.frame();
  return { opening, posted: worker.posted };
}

function newest(cells) {
  check(at(cells, "pointerX") === 500 * SCALE && at(cells, "pointerY") === -250 * SCALE, `the pointer is ${cells}`);
  check(at(cells, "buttons") === 3, `the buttons are ${at(cells, "buttons")}`);
  check(at(cells, "version") % 2 === 0, "the state is still being written");
}

const SCENARIOS = {
  sab_coalesce() {
    const { opening, posted } = moves(true);
    check(posted.length === 0, `500 moves posted ${posted.length} messages`);
    check(opening.length === 1 && opening[0].shared.buffer instanceof SharedArrayBuffer, "the memory was not sent once");
    newest(opening[0].shared);
  },
  posted_once_a_frame() {
    const { opening, posted } = moves(false);
    check(opening.length === 0, "a page that posts sent something at start");
    check(posted.length === 1, `500 moves posted ${posted.length} messages`);
    check(posted[0].cells.length === CELLS.length, `${posted[0].cells.length} cells posted, not ${CELLS.length}`);
    newest(posted[0].cells);
  },
  boot_selects_backend() {
    const chosen = (scope) => chooseTransport(scope);
    check(chosen({ crossOriginIsolated: true, SharedArrayBuffer }) === "shared", "isolated, it did not choose shared");
    check(chosen({ crossOriginIsolated: true }) === "posted", "with no SharedArrayBuffer it chose shared");
    const plain = page(false);
    const input = openInput(new plain.Worker(), plain);
    check(input.transport === "posted", `not isolated, it chose ${input.transport}`);
    const isolated = page(true);
    const same = openInput(new isolated.Worker(), isolated);
    check(Object.keys(same).join() === Object.keys(input).join(), "the two transports have different interfaces");
  },
  transports_equal() {
    const stamps = [true, false].map((isolated) => {
      const scope = page(isolated);
      const worker = new scope.Worker();
      const input = openInput(worker, scope);
      const engine = openEngine(worker, input, { onSnapshot() {}, onRefused() {}, onFailed() {} });
      for (let i = 0; i < 300; i++) {
        input.pointer(i * 1.7, i / 3, i % 5 !== 0, i % 2);
        input.add({ panX: 900 + i / 7, panY: -i / 7, zoom: Math.sin(i), tiltX: 0.1 });
        if (i % 7 === 6) engine.setField(`edit ${i}`);
        if (i % 3 === 0) scope.frame();
      }
      return worker.posted.filter((m) => m.type === "set_field");
    });
    check(stamps[0].length === 42, `${stamps[0].length} edits`);
    stamps[0].forEach((edit, i) => {
      const other = stamps[1][i];
      check(edit.text === other.text && edit.cells.join() === other.cells.join(), `edit ${i} differs: ${edit.cells} and ${other.cells}`);
      check(!(edit.cells.buffer instanceof SharedArrayBuffer), "an edit carries the live memory, not a copy");
    });
  },
  slow_drag_keeps_its_fractions() {
    const scope = page(false);
    const worker = new scope.Worker();
    const input = openInput(worker, scope);
    for (let i = 0; i < 100_000; i++) input.add({ panX: 1 / (3 * SCALE) });
    scope.frame();
    const total = at(worker.posted[0].cells, "panX");
    check(total === 33_333, `the drag totals ${total}, not 33333`);
  },
  canvas_once() {
    const scope = page(true);
    const worker = new scope.Worker();
    const engine = openEngine(worker, openInput(worker, scope), { onSnapshot() {}, onRefused() {}, onFailed() {} });
    const canvas = {};
    engine.canvas(canvas, { width: 1, height: 1 });
    try { engine.canvas(canvas, { width: 1, height: 1 }); } catch { /* refused */ }
    const handed = worker.posted.filter((m) => m.type === "canvas");
    check(handed.length === 1, "the canvas was handed over twice");
    check(handed[0].transfer[0] === canvas, "the canvas was copied, not transferred");
  },
  inspector_latest_wins() {
    const scope = page(true);
    const answered = [];
    const inspector = openInspector({ onAnswer: (text) => answered.push(text), onFailed: (e) => { throw new Error(e); }, scope });
    const [worker] = scope.workers;
    for (let i = 0; i < 3; i++) inspector.ask((id) => String(id));
    check(worker.posted.map((m) => m.text).join() === "1", `sent before an answer: ${worker.posted.map((m) => m.text)}`);
    check(Atomics.load(worker.posted[0].wanted, 0) === 3, "the first march was not told to stop");
    worker.onmessage({ data: { type: "inspected", text: "1" } });
    check(worker.posted.map((m) => m.text).join() === "1,3", `sent: ${worker.posted.map((m) => m.text)}`);
    worker.onmessage({ data: { type: "inspected", text: "3" } });
    check(answered.join() === "3", `answered: ${answered}`);
    inspector.ask((id) => String(id));
    inspector.clear();
    worker.onmessage({ data: { type: "inspected", text: "4" } });
    check(answered.join() === "3", `answered after a clear: ${answered}`);
  },
  async period_runs_from_the_post() {
    writeFileSync(join(dir, "gui.js"), `
      export default async () => {};
      export const engine_open = () => {}, engine_input = () => {}, engine_shared_input = () => {}, engine_set_field = () => {};
      export const engine_frame = () => engine.write(), engine_posted = (now) => engine.told.push(now);`);
    let now = 0;
    const { requestAnimationFrame, frame } = page(false);
    const posts = [];
    Object.defineProperty(globalThis, "performance", { value: { now: () => now } });
    globalThis.self = Object.assign(globalThis, { requestAnimationFrame, postMessage: () => posts.push(now) });
    globalThis.engine = { told: [], write: () => { now += 85; return "text"; } };
    await load("engine-worker.js");
    await new Promise((resolve) => setTimeout(resolve));
    frame();
    check(posts.join() === "85", `posted at ${posts}`);
    check(engine.told.join() === "85", `the engine was told of a post at: ${engine.told.join() || "none"}`);
  },
  async snapshots_resume_after_a_refusal() {
    // The worker's script over a module whose engine refuses while `engine.says` throws.
    writeFileSync(join(dir, "gui.js"), `
      export default async () => {};
      export const engine_open = () => {}, engine_input = () => {}, engine_shared_input = () => {}, engine_posted = () => {};
      export const engine_set_field = (cells, text) => engine.edit(text);
      export const engine_frame = () => engine.says();`);
    const { requestAnimationFrame, frame } = page(false);
    const posted = [];
    globalThis.self = Object.assign(globalThis, { requestAnimationFrame, postMessage: (m) => posted.push(m) });
    globalThis.engine = { says: () => "one", edit: () => {} };
    const sent = () => posted.splice(0).map((m) => `${m.type} ${m.text ?? m.reason}`).join();
    const settle = () => new Promise((resolve) => setTimeout(resolve));
    await load("engine-worker.js");
    await settle();
    frame();
    check(sent() === "snapshot one", "no first snapshot");
    engine.says = () => { throw "too large"; };
    for (let i = 0; i < 5; i++) frame();
    const said = sent();
    check(said === "refused too large", `five refusals said: ${said}`);
    engine.edit = (text) => { engine.says = () => text; };
    self.onmessage({ data: { type: "set_field", text: "two", cells: [] } });
    await settle();
    frame();
    const after = sent();
    check(after === "snapshot two", `after an edit that fits: ${after || "nothing"}`);
    let calls = 0;
    engine.says = () => { calls++; throw new Error("unreachable"); };
    for (let i = 0; i < 5; i++) frame();
    const last = sent();
    check(last === "failed unreachable" && calls === 1, `a trap said ${last} in ${calls} calls`);
  },
  layout() {
    console.log(`${CELLS} ${SCALE}`);
  },
};

await SCENARIOS[scenario]();
