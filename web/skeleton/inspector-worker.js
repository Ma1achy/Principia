// The inspector's worker: its own wasm context, which traces the pixel it is asked for and posts the trace back.
import init, { inspect } from "./gui.js";

const ready = init();

self.onmessage = async ({ data }) => {
  try {
    await ready;
    self.postMessage({ type: "inspected", text: inspect(data.text, data.wanted ?? undefined) });
  } catch (e) {
    self.postMessage({ type: "failed", reason: String(e?.message ?? e) });
  }
};
