// The page's end of the inspector worker: the newest request only. `ask` returns at once; `onAnswer` is given the answer's
// text, and only for the request asked last. A march in hand is told to stop through one shared word, the number of the
// request now wanted; without shared memory it runs to its end and its answer is dropped.
import { chooseTransport } from "./input.js";

export function openInspector({ onAnswer, onFailed, scope = globalThis }) {
  const wanted = chooseTransport(scope) === "shared" ? new Int32Array(new scope.SharedArrayBuffer(4)) : null;
  const worker = new scope.Worker(new URL("inspector-worker.js", import.meta.url), { type: "module" });
  let last = 0;
  let marching = null;
  let waiting = null;

  const want = () => {
    last = (last + 1) | 0;
    if (wanted) Atomics.store(wanted, 0, last);
    return last;
  };
  const next = () => {
    marching = waiting;
    waiting = null;
    if (marching) worker.postMessage({ type: "inspect", text: marching.text, wanted });
  };
  worker.onmessage = ({ data }) => {
    const { id } = marching;
    next();
    if (id !== last) return;
    if (data.type === "inspected") onAnswer(data.text);
    else onFailed(data.reason);
  };
  worker.onerror = (e) => onFailed(e.message || "the inspector's worker failed to load");

  return {
    // `request(id)` gives the text of the request numbered `id`.
    ask(request) {
      const id = want();
      waiting = { id, text: request(id) };
      if (!marching) next();
    },
    // Nothing is wanted: the march in hand stops, and its answer goes nowhere.
    clear() {
      want();
      waiting = null;
    },
    close() {
      worker.terminate();
    },
  };
}
