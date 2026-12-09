// Stands in for the canvas's present path in a headless browser that has no real surface: there, the first
// `getCurrentTexture()` of a configured canvas loses the device, so the app's frames would draw nothing. The canvas
// hands out one offscreen texture instead, which `window.__readback()` copies back as an image. Everything else the
// app does (compile, draw, upload) runs on the browser's own WebGPU.
(() => {
  // WebKit's Linux build has no WebGPU: there is no canvas to stand in for.
  if (typeof GPUCanvasContext === 'undefined') return;
  // The smoke's own submissions, which a control that freezes the app's drawing lets through (`window.__freeze`).
  const submit = (device, buffers) => { window.__reading = true; try { device.queue.submit(buffers); } finally { window.__reading = false; } };
  const realSubmit = GPUQueue.prototype.submit;
  GPUQueue.prototype.submit = function (buffers) { return window.__freeze && !window.__reading ? undefined : realSubmit.call(this, buffers); };
  const cfg = new WeakMap(); let last = null, tex = null, lost = false, lostMsg = '';
  const oc = GPUCanvasContext.prototype.configure;
  GPUCanvasContext.prototype.configure = function (c) { cfg.set(this, c); c.device.lost.then((i) => { lost = true; lostMsg = i.reason + ' ' + i.message; }); };
  GPUCanvasContext.prototype.unconfigure = function () {};
  GPUCanvasContext.prototype.getCurrentTexture = function () {
    const c = cfg.get(this); const cv = this.canvas;
    if (!tex || tex.width !== cv.width || tex.height !== cv.height) {
      tex = c.device.createTexture({ size: [cv.width, cv.height], format: c.format, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC | GPUTextureUsage.TEXTURE_BINDING });
      last = { device: c.device, format: c.format };
    }
    window.__frames = (window.__frames || 0) + 1;
    return tex;
  };
  // The smoke's controls: destroy the device, or draw a blank frame over the figure.
  window.__destroyDevice = () => last?.device.destroy();
  window.__blankFigure = () => {
    if (!tex) return;
    const e = last.device.createCommandEncoder();
    e.beginRenderPass({ colorAttachments: [{ view: tex.createView(), clearValue: { r: 0, g: 0, b: 0, a: 1 }, loadOp: 'clear', storeOp: 'store' }] }).end();
    submit(last.device, [e.finish()]);
  };
  window.__lost = () => (lost ? lostMsg : null);
  // Reads the texture back: [w, h, rgba bytes as base64 PNG data URL]
  window.__readback = async () => {
    if (!tex) return null;
    const { device, format } = last; const w = tex.width, h = tex.height; const bpr = Math.ceil(w * 4 / 256) * 256;
    const buf = device.createBuffer({ size: bpr * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
    const e = device.createCommandEncoder(); e.copyTextureToBuffer({ texture: tex }, { buffer: buf, bytesPerRow: bpr }, [w, h]); submit(device, [e.finish()]);
    await buf.mapAsync(GPUMapMode.READ); const src = new Uint8Array(buf.getMappedRange());
    const out = new Uint8ClampedArray(w * h * 4); const bgra = format.startsWith('bgra');
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const i = y * bpr + x * 4, o = (y * w + x) * 4; out[o] = bgra ? src[i + 2] : src[i]; out[o + 1] = src[i + 1]; out[o + 2] = bgra ? src[i] : src[i + 2]; out[o + 3] = 255; }
    buf.unmap(); buf.destroy();
    const cv = document.createElement('canvas'); cv.width = w; cv.height = h; cv.getContext('2d').putImageData(new ImageData(out, w, h), 0, 0);
    // distinct colours as a coarse count
    const seen = new Set(); for (let i = 0; i < out.length; i += 4 * 97) seen.add((out[i] >> 4) + ',' + (out[i + 1] >> 4) + ',' + (out[i + 2] >> 4));
    return { w, h, colours: seen.size, png: cv.toDataURL('image/png') };
  };
})();
