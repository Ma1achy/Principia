// The independent oracle for the Inspector's shape-sphere point: the decode maths of docs/gui/reference/ic_inspector.html
// (its `canonicalise`, and `shapePoint` of the α, β it returns), run as the page has it.
//
// The functions are cut out of the page's own text at run time and evaluated in a bare context: a pasted copy would be
// a third implementation. The page's `canonicalise` mirrors a clockwise state so that β ∈ (0, π): its point is
// (n₁, n₂, |n₃|), the upper half only, and the Rust side folds its own to compare.
//
// Usage: node run_oracle.mjs <page.html>, with `[{"m": [..3], "r": [[x, y] × 3], "v": [[x, y] × 3]}, …]` on stdin;
// prints `[[n₁, n₂, n₃], …]`, one per state.

import { readFileSync } from "node:fs";
import vm from "node:vm";

const page = readFileSync(process.argv[2], "utf8");
const script = page.slice(page.indexOf("<script>") + 8, page.lastIndexOf("</script>"));

// From the constants through `canonicalise` and `shapePoint`: the physics block, before the page's drawing helpers.
const from = script.indexOf("const PARAMS");
const to = script.indexOf("function invariants");
if (from < 0 || to < from || !script.slice(from, to).includes("const shapePoint=")) {
  console.error("the page's physics block was not found");
  process.exit(2);
}
const context = vm.createContext({ Math });
vm.runInContext(`${script.slice(from, to)}\nthis.canonicalise = canonicalise; this.shapePoint = shapePoint;`, context);

const states = JSON.parse(readFileSync(0, "utf8"));
const out = states.map((s) => {
  const bodies = s.m.map((m, k) => ({ m, r: s.r[k], v: s.v[k] }));
  const c = context.canonicalise(bodies);
  return context.shapePoint(c.alpha, c.beta);
});
process.stdout.write(JSON.stringify(out));
