# usage: build_runtime.py OUT_WEB_DIR   (reads p4/*.dc.html from the working folder)
import re, json, os, sys
OUT=sys.argv[1]
os.makedirs(OUT,exist_ok=True)
VARIANTS={'icon-light':'Dragonfly','icon-dark':'DragonflyNight','title-2d-light':'WordFlat','title-2d-dark':'WordFlatNight','title-2d-subtitle-light':'WordFlatSub','title-2d-subtitle-dark':'WordFlatSubNight'}
RUNTIME=r'''
  class DCLogic { constructor(props) { this.props = props || {}; this.state = {}; } setState(s) { Object.assign(this.state, s); if (this.__r) this.__r(); } }
  function expand(tpl, v) {
    let out = tpl.replace(/<sc-for list="\{\{(\w+)\}\}" as="(\w+)"[^>]*>([\s\S]*?)<\/sc-for>/g, (m, L, as, inner) =>
      (v[L] || []).map(x => inner.replace(new RegExp('\\{\\{' + as + '\\.(\\w+)\\}\\}', 'g'), (mm, k) => x[k])).join(''));
    return out.replace(/\{\{(\w+)\}\}/g, (m, k) => v[k]);
  }
'''
for name,board in VARIANTS.items():
    h=open(f'p4/{board}.dc.html').read()
    svg=re.search(r'<svg[\s\S]*?</svg>',h).group(0)
    root=re.search(r'<x-dc>[\s\S]*?(<div style="[^"]*">)\s*<svg',h).group(1)
    js=re.search(r'data-dc-script[^>]*>([\s\S]*?)</script>',h).group(1)
    props=json.loads(re.search(r"data-props='([^']*)'",h).group(1))
    defaults={k:v['default'] for k,v in props.items() if not k.startswith('$') and 'default' in v}
    W,H=props['$preview']['width'],props['$preview']['height']
    lib=f'''/* Principia mark: {name}. Self-contained: no dependencies.
   Usage: PrincipiaMark['{name}'].mount(element, {{ speed, glow, weight, size, still, frame, transparent, backdrop }})
          PrincipiaMark['{name}'].svgAt(t, props)  -> SVG string of the frame at time t (seconds)
   Generated from the three-body simulations in ../python.  */
(function () {{
{RUNTIME}
  const TEMPLATE = {json.dumps(root+svg+'</div>')};
  const DEFAULTS = {json.dumps(defaults)};
  const SIZE = [{W}, {H}];
{js}
  function make(props) {{ return new Component(Object.assign({{}}, props)); }}
  function svgAt(t, props) {{ const c = make(Object.assign({{ still: true, frame: t }}, props)); return expand(TEMPLATE, c.renderVals()); }}
  function mount(el, props) {{
    const c = make(props);
    c.__r = () => {{ el.innerHTML = expand(TEMPLATE, c.renderVals()); }};
    c.__r(); if (c.componentDidMount) c.componentDidMount();
    return {{ destroy() {{ if (c.componentWillUnmount) c.componentWillUnmount(); }}, seek(t) {{ if (c.componentWillUnmount) c.componentWillUnmount(); c.props.still = true; c.props.frame = t; c.__r(); }} }};
  }}
  const g = typeof window !== 'undefined' ? window : globalThis;
  g.PrincipiaMark = g.PrincipiaMark || {{}};
  g.PrincipiaMark['{name}'] = {{ mount, svgAt, size: SIZE, defaults: DEFAULTS }};
}})();
'''
    open(f'{OUT}/principia-{name}.js','w').write(lib)
    dark='dark' in name
    bg='#0d0c0b' if dark else '#efe9dc'
    open(f'{OUT}/{name}.html','w').write(f'''<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Principia · {name}</title>
<style>html,body{{margin:0;height:100%;background:{bg}}}body{{display:grid;place-items:center}}#m{{line-height:0}}</style></head>
<body><div id="m"></div>
<script src="principia-{name}.js"></script>
<script>
  // ?t=12 shows a still frame at 12 s; otherwise it animates
  const q = new URLSearchParams(location.search), t = q.get('t');
  const props = t !== null ? {{ still: true, frame: +t }} : {{}};
  if (q.get('transparent') === '0') props.transparent = false;
  if (q.get('size')) props.size = +q.get('size');
  if (q.get('weight')) props.weight = +q.get('weight');
  window.__mark = PrincipiaMark['{name}'].mount(document.getElementById('m'), props);
  window.__seek = (s) => window.__mark.seek(s);
</script></body></html>
''')
    print(name, len(lib))
# animated favicon
open(f'{OUT}/favicon-animated.js','w').write('''/* Animated Principia favicon (Chrome, Edge, Firefox; Safari keeps the static favicon).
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
''')
open(f'{OUT}/favicon-demo.html','w').write('''<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Principia</title>
<link rel="icon" href="../../icons/web/favicon.ico" sizes="any">
<script src="favicon-animated.js" data-frames="../../icons/web/" defer></script>
<style>body{font:16px/1.5 "Helvetica Neue",Helvetica,Arial,sans-serif;margin:48px;color:#1d1b19;background:#efe9dc}@media (prefers-color-scheme: dark){body{background:#0d0c0b;color:#efe9dc}}</style>
</head><body><p>Look at this tab: the favicon is animated.</p></body></html>
''')
