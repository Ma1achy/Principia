/* Animated Principia favicon (Chrome, Edge, Firefox; Safari keeps the static favicon).
   Serve favicon-frames-light.png and favicon-frames-dark.png (icons/web/) from the same directory as this file,
   or name theirs, relative to this file, in the script tag's data-frames.
   It follows prefers-color-scheme, redraws the tab icon 8 times a second, and pauses when the tab is hidden.
   The frames are the brand's mark drawn ahead of time. Don't draw them from the SVG here: the browser keeps megabytes
   for every new SVG image, over a gigabyte in the first minute. */
(function () {
  const FRAMES = 288, COLUMNS = 20, PX = 64, LOOP = 36, STILL = 17 - 6;
  const own = document.currentScript, base = new URL(own.dataset.frames || '', own.src);
  const link = document.querySelector('link[rel~="icon"]') || Object.assign(document.head.appendChild(document.createElement('link')), { rel: 'icon' });
  const cv = document.createElement('canvas'); cv.width = cv.height = PX; const cx = cv.getContext('2d');
  const dark = matchMedia('(prefers-color-scheme: dark)');
  const reduce = matchMedia('(prefers-reduced-motion: reduce)');
  const t0 = performance.now();
  let icons = [], atlas = null, shown = -1;
  function draw() {
    if (!atlas.complete || !atlas.naturalWidth) return;
    const t = reduce.matches ? STILL : (performance.now() - t0) / 1000;
    const i = Math.floor((t / LOOP) * FRAMES) % FRAMES;
    if (i === shown) return;
    if (!icons[i]) {
      cx.clearRect(0, 0, PX, PX);
      cx.drawImage(atlas, (i % COLUMNS) * PX, Math.floor(i / COLUMNS) * PX, PX, PX, 0, 0, PX, PX);
      icons[i] = cv.toDataURL('image/png');
    }
    shown = i;
    link.href = icons[i];
  }
  function load() {
    icons = []; shown = -1;
    atlas = new Image();
    atlas.onload = draw;
    atlas.src = new URL(dark.matches ? 'favicon-frames-dark.png' : 'favicon-frames-light.png', base).href;
  }
  load();
  dark.addEventListener('change', load);
  setInterval(() => { if (!document.hidden) draw(); }, (1000 * LOOP) / FRAMES);
})();
