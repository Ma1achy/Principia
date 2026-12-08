// Renders the proof of concept's own trace drawing (docs/gui/reference/trace/trace_markers.html, `drawTrace`) in a
// headless browser on a fixed trajectory, for the golden test in crates/gui/src/tests/real_field.rs.
//
//   NODE_PATH=$(npm root -g) node crates/gui/golden/poc_trace.js
//
// writes trace_fixture.json (the trajectory and each case's settings) and poc_<case>.png beside it. The trajectory is
// a spiral on a 600 × 600 canvas drawn at the display scale s = 1.5 (the app's captures'): 400 × 400 points.
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const here = __dirname;
const root = path.join(here, '..', '..', '..');
const N = 300, TEND = 20;
const pts = [];
for (let i = 0; i <= N; i++) {
  const a = i * 0.025, r = 60 + 25 * a;
  const d = 3 * (0.5 + 0.5 * Math.sin(0.9 * a));
  pts.push({ x: 300 + r * Math.cos(a), y: 300 + r * Math.sin(a), t: i * TEND / N, d });
}
const BACKGROUND = '#3462E0';
// Each case: the proof of concept's control values (by element id), and the app's settings, by name.
const cases = [
  { name: 'filled_fixed', poc: { tick: '2', tickl: false, ash: 'filled', aev: 'dt', aval: '10', asz: '8', col: 'fixed', m_end: false },
    app: { arrow_shape: 'filled', arrow_spacing: 'time', arrow_value: 10, colouring: 'fixed', ramp: 'sunset' } },
  { name: 'chevron_ramp', poc: { tick: '5', tickl: false, ash: 'chevron', aev: 'px', aval: '12', asz: '10', col: 'time', ramp: 'viridis', m_end: false },
    app: { arrow_shape: 'chevron', arrow_spacing: 'path', arrow_value: 12, arrow_size: 10, tick_every: 5, colouring: 'time', ramp: 'viridis' } },
  { name: 'notched_count', poc: { tick: '0', tickl: false, ash: 'notched', aev: 'n', aval: '30', asz: '12', col: 'fixed', m_end: false },
    app: { arrow_shape: 'notched', arrow_spacing: 'count', arrow_value: 30, arrow_size: 12, tick_every: 0, colouring: 'fixed', ramp: 'sunset' } },
  { name: 'barb_dot', poc: { tick: '2', tickl: false, ash: 'barb', aev: 'dt', aval: '15', asz: '9', col: 'time', ramp: 'ember', m_end: false },
    app: { arrow_shape: 'barb', arrow_spacing: 'time', arrow_value: 15, arrow_size: 9, colouring: 'time', ramp: 'ember' } },
];
fs.writeFileSync(path.join(here, 'trace_fixture.json'), JSON.stringify({ size: 600, background: BACKGROUND, t_end: TEND, points: pts, cases }, null, 1));

(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1400, height: 900 } });
  p.on('pageerror', e => { console.log('PAGEERR', e.message); process.exitCode = 1; });
  await p.goto('file://' + path.join(root, 'docs/gui/reference/trace/trace_markers.html'));
  await p.waitForTimeout(1500);
  for (const c of cases) {
    const url = await p.evaluate(({ pts, c, BACKGROUND, TEND }) => {
      chart.W = 400; // the proof of concept's display scale s = cv.width / chart.W = 600 / 400 = 1.5, the app's captures'
      cv.width = cv.height = 600;
      g.fillStyle = BACKGROUND; g.fillRect(0, 0, cv.width, cv.height);
      for (const [id, v] of Object.entries(c.poc)) { const el = $(id); if (typeof v === 'boolean') el.checked = v; else el.value = v; }
      setRamp();
      const R = { pts: pts.map(q => ({ P: [q.x, q.y], t: q.t, d: q.d, r: true, e: {} })), tEnd: TEND, sim: { event: { kind: 'collision', t: TEND, pair: [0, 1] } }, ic: { r: [[0, 0], [1, 0], [0, 1]] }, copies: [], syz: [], seams: [], dom: [] };
      drawTrace(R, [0xff, 0xf2, 0x7a], true);
      return cv.toDataURL('image/png');
    }, { pts, c, BACKGROUND, TEND });
    fs.writeFileSync(path.join(here, 'poc_' + c.name + '.png'), Buffer.from(url.split(',')[1], 'base64'));
    console.log('wrote', c.name);
  }
  await b.close();
})();
