// The engine's worker: its own wasm context, which holds the state store, takes the edits and the input in and posts the
// snapshot out. It has no canvas and draws nothing: the figure's frame loop is not in a worker yet, so the page does not
// start this one.
import init, { engine_frame, engine_input, engine_open, engine_posted, engine_set_field, engine_shared_input } from "./gui.js";

const ready = init().then(() => engine_open());

// A refusal is a string and leaves the engine whole: a later edit can put right what it refused. Anything else is a trap in
// the module, whose state may be half written: don't call it again.
const isRefusal = (e) => typeof e === "string";

function report(e) {
  self.postMessage({ type: "failed", reason: String(e?.message ?? e) });
}

function refused(reason) {
  self.postMessage({ type: "refused", reason });
}

// Whether the last snapshot due was refused: said once, not ten times a second.
let refusing = false;

function frame() {
  try {
    const text = engine_frame(performance.now());
    if (text !== undefined) {
      refusing = false;
      self.postMessage({ type: "snapshot", text });
      engine_posted(performance.now());
    }
  } catch (e) {
    if (!isRefusal(e)) return report(e);
    if (!refusing) refused(e);
    refusing = true;
  }
  requestAnimationFrame(frame);
}

// Every message waits for the module, in the order it came.
self.onmessage = ({ data }) => {
  ready
    .then(() => {
      if (data.type === "set_field") engine_set_field(data.cells, data.text);
      else if (data.shared) engine_shared_input(data.shared);
      else if (data.type === "input") engine_input(data.cells);
    })
    .catch((e) => (isRefusal(e) ? refused(e) : report(e)));
};

ready.then(() => requestAnimationFrame(frame), report);
