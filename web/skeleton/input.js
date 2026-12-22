// The page's end of the input the engine's worker reads each frame (crates/engine/src/wasm/input.rs): the pointer and the
// totals of the pan, zoom and tilt since the page opened, as signed 32-bit cells. One layout, two transports, picked once
// at start: shared memory where the page is cross-origin isolated, otherwise one message an animation frame. Nothing past
// `openInput` knows which.

// The cells in the engine's order: a test holds them to `Cell::ALL`.
export const CELLS = ["version", "edits", "pointerX", "pointerY", "buttons", "panX", "panY", "zoom", "tiltX", "tiltY"];
// The fixed-point steps in one unit.
export const SCALE = 65536;

const AT = Object.fromEntries(CELLS.map((name, i) => [name, i]));
const TOTALS = ["panX", "panY", "zoom", "tiltX", "tiltY"];
const LIMIT = 2 ** 31 - 1;

export function chooseTransport(scope = globalThis) {
  return scope.crossOriginIsolated === true && typeof scope.SharedArrayBuffer === "function" ? "shared" : "posted";
}

// The input to `worker`. Its first message is `{ type: "input", shared }`, the memory, where the transport is shared.
export function openInput(worker, scope = globalThis) {
  const transport = chooseTransport(scope);
  const count = CELLS.length;
  const cells = new Int32Array(transport === "shared" ? new scope.SharedArrayBuffer(4 * count) : count);
  const totals = Object.fromEntries(TOTALS.map((name) => [name, 0]));
  if (transport === "shared") worker.postMessage({ type: "input", shared: cells });

  let waiting = false;
  const post = () => {
    waiting = false;
    worker.postMessage({ type: "input", cells: cells.slice() });
  };

  // The version is odd while the cells change, so a reader never takes half a state.
  const write = (change) => {
    Atomics.add(cells, AT.version, 1);
    change((name, value) => Atomics.store(cells, AT[name], value));
    Atomics.add(cells, AT.version, 1);
    if (transport === "posted" && !waiting) {
      waiting = true;
      scope.requestAnimationFrame(post);
    }
  };
  const fixed = (value) => Math.max(-LIMIT, Math.min(LIMIT, Math.round(value * SCALE)));

  return {
    transport,
    // The pointer in points, `on` the canvas or off it; `buttons` as the DOM gives it.
    pointer(x, y, on, buttons = 0) {
      write((set) => {
        set("pointerX", fixed(x));
        set("pointerY", fixed(y));
        set("buttons", (buttons << 1) | (on ? 1 : 0));
      });
    },
    // Adds a gesture's step. The total is kept whole here and wraps in its cell: don't round the step, or a slow drag
    // loses its fractions.
    add(step) {
      write((set) => {
        for (const [name, by] of Object.entries(step)) {
          totals[name] += by * SCALE;
          set(name, Math.round(totals[name]) | 0);
        }
      });
    },
    // The state an edit is sent with, that edit counted.
    stampEdit() {
      write((set) => set("edits", (Atomics.load(cells, AT.edits) + 1) | 0));
      return new Int32Array(cells);
    },
  };
}
