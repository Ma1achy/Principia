// The page's end of the engine's worker: the three crossings of engine state and nothing else. An edit goes in as text, a
// snapshot comes out as text, and the figure's canvas is handed over once. `onRefused` is told of an edit or a snapshot the
// engine refused, and snapshots go on; after `onFailed` there are no more.
export function openEngine(worker, input, { onSnapshot, onRefused, onFailed }) {
  let handed = false;
  worker.onmessage = ({ data }) => {
    if (data.type === "snapshot") onSnapshot(data.text);
    else if (data.type === "refused") onRefused(data.reason);
    else if (data.type === "failed") onFailed(data.reason);
  };
  worker.onerror = (e) => onFailed(e.message || "the engine's worker failed to load");
  return {
    canvas(offscreen, size) {
      if (handed) throw new Error("the canvas was already handed to the engine");
      handed = true;
      worker.postMessage({ type: "canvas", canvas: offscreen, ...size }, [offscreen]);
    },
    // The edit goes with the input as it stands, so the engine applies what the user did before it, before it.
    setField(text) {
      worker.postMessage({ type: "set_field", text, cells: input.stampEdit() });
    },
  };
}
