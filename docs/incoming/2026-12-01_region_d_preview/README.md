# Region D lifetime maps (CPU), to set beside the Maasai shield

Our own output only. The book's and the paper's figures are not in the repo.

## What is here

Command: `cargo build --release -p engine --example region_d_map`, then
`region_d_map NAME XMIN XMAX YMIN YMAX W H HORIZON OUTDIR RULE [RCOLL [f32|f64]]` (book coordinates, horizon in initial
crossing times). Every image below: f64 march (Heggie x RK4 under the kernel's wrapper cadence), collision radius 0
(no collision detector), exact rest, equal masses, horizon 150 crossing times, stop on the first escape label, 4 cores
(3 workers on the engine's pool). `NAME.png` is on the book-scale legend, `NAME_ramp.png` the blue-to-yellow ramp;
`NAME.raw` holds per pixel the class, lifetime, d_min and the crossing-time factor (format in the example's header);
`log.txt` the commands and timings. Wall times in the table are for the whole render.

| image (window in book coordinates, 100 x 175 unless noted) | rule | escape | bound at horizon | failure | wall |
|---|---|---|---|---|---|
| `lens_anosova_rcoll0_f64_100x175` full lens x [-1, 1], y [-1.75, 1.75] | Anosova (Lehto) | 11305 | 847 (6.90 %) | 124 | 468 s |
| `lens_breakup_rcoll0_f64_100x175` | Lehto's breakup | 11347 | 805 (6.56 %) | 124 | 520 s |
| `lens_fewbody_rcoll0_f64_100x175` | Fewbody | 11309 | 843 (6.87 %) | 124 | 426 s |
| `lens_closure_rcoll0_f64_100x175` | Closure | 9434 | 2718 (22.14 %) | 124 | 869 s |
| `lens_energy_rcoll0_f64_100x175` | EnergyFloor | 11724 | 428 (3.49 %) | 124 | 281 s |
| `lens_distance_rcoll0_f64_100x175` | DistanceFloor | 12130 | 22 (0.18 %) | 124 | 196 s |
| `lens_chazy_rcoll0_f64_100x175` | Chazy | 12060 | 92 (0.75 %) | 124 | 235 s |
| `quarter_anosova_rcoll0_f64_100x175` x [0, 1], y [0, 1.75] | Anosova | 11406 | 849 (6.91 %) | 30 | 366 s |
| `zoom46_anosova_rcoll0_f64_100x100` x [0.40, 0.60], y [0.90, 1.10] (Fig. 4.6 right) | Anosova | 9077 | 923 (9.23 %) | 0 | 343 s |

No collision is counted (radius 0). The images are smaller than the 400 x 700 asked for at the start (the owner's
priority change asked for speed): the rule set and the quarter are 100 x 175, the zoom 100 x 100. The Fig. 4.7 zooms
were not rendered. Earlier renders kept for contrast, by what is different about them:
`lens_anosova_rcoll1e-6_h18cr.png` (f32, collision radius 1e-6: 19 % of pixels are collisions; horizon 100 canonical
units, about 18 crossing times, 72 % still bound), `lens_anosova_rcoll0_100x175_outer-abs-a-reading.png` (f32, radius 0,
the escaper's outer |a| read as its size: 73 % still bound, 9 % failures), `lens_anosova_rcoll0_100x175` (f32, the
corrected rule, 5.9 % bound, 1122 failures, the f32 monitor's non-finite energy at a close approach). `diagnosis/` holds
the inspector's output for the 50 bound, 20 f32-against-f64 and 10 independent-integrator pixels.

## Time unit

Lifetimes are in the example's canonical units (G = 1, M = 1, I = 1 at the start) and, for the images, in initial
crossing times. The factor from canonical time to crossing times is per pixel (`unit` in the raw file; 0.15 to 0.25,
median 0.18): time in the paper's frame (G = 1, masses 1, pair at unit separation) is canonical time times
ell^1.5 / sqrt(3), and the crossing time is R^1.5 with R the longest side of the initial triangle (see the tables for
three other readings).

Book coordinates are twice the third-body plane's (xi, eta): book x = 2 xi, book y = 2 eta. The lens
(|xi| + 1/2)^2 + eta^2 <= 1 then spans x in [-1, 1] at y = 0 and y in [-1.732, 1.732] at x = 0.

## Criteria, written before the measurements were run

Symmetry (full lens, Anosova rule). For every pixel pair mirrored about x = 0, and about y = 0 (the grid is
symmetric, so each pixel has exactly one partner): the fraction whose outcome class matches; the fraction of
pairs whose lifetimes agree to 1e-9 relative (both classed alike). Split by "clean": a pixel is clean when all 8
neighbours have its class and a lifetime within 5 % of its own; a pair is "clean" when both members are.
Expectation, not a gate: clean pairs match in class at >= 99 %; the rest may mismatch from rounding.

Bands. Clean blue spike along x = 0 near the tips: in the strip |x| <= 0.03 with |y| >= 1.4, the fraction of
escape pixels with lifetime below the lens's median escape lifetime, compared with the same fraction over the
whole lens. Present when the strip's fraction is >= 0.8 and exceeds the lens-wide one by >= 0.3.
Wide blue at the left and right edges: the same test over the strip |y| <= 0.1, |x| >= 0.85.

## Diagnosis of the radius-0 render (73 % bound, 9 % failures), criteria written before the runs

All on the 100 x 175 full lens, radius 0, horizon 150 initial crossing times, Anosova rule, pixel lists chosen from
that render's raw file (evenly spaced in index among the class asked for).

1. 50 bound-at-horizon pixels (f32, as rendered): the elements of the final state. A pixel is "a long elliptic
   excursion" if the outer/inner a ratio is between 10 and 2000 with the outer orbit elliptic (E_out < 0); "a compact
   bound triple" if the ratio is below 10; "an escape the rule missed" if E_out > 0 and receding with ratio >= 100.
   Expectation: if most are excursions, the long tail is the rule's 2000 cap and more time would resolve them.
2. The 1150 failures: the failure detail and time of 10 failing pixels, with the step count. Expectation: a
   non-finite monitored quantity at a close approach (f32 positions cannot hold a separation below ~1e-7).
3. 20 pixels (10 failing, 10 escaping) at f32 and f64: class agreement >= 90 %; for escapes in both, lifetimes
   within 10 %. Chaotic divergence is expected to break the second for some pixels; reported, not tuned.
4. 10 escaping pixels with d_min > 1e-3 and lifetime < 30 crossing times, f64 Dormand-Prince (rtol 1e-12), the
   same rule read every 0.4 canonical time units: class agreement and lifetime within one sample (0.4) or 5 %.
5. The time factor for 3 pixels, printed by the run (crossing times per canonical unit).

## Does a kernel escape rule read the wrong quantity too?

No. The wrong reading was in this example's Anosova rule alone: it took the escaper's outer-orbit |a| as the size of its
orbit, which for a fast hyperbolic escaper is small whatever its distance. The kernel's rules read other quantities:
Fewbody and Chazy's tidal gate use the pair's apocentre over the outer body's distance (`chazy::tidal_ratio`), Chazy's
hierarchy gate the distance over the pair's separation (`chazy::hierarchy_ratio`), EnergyFloor the two-body energies
of the outer body, DistanceFloor its distance from the other two's centre of mass, Closure the shape's closure and
E_rel. None divides an outer |a| by the binary's a, so no test was written and the kernel is untouched.

## Colour scale of the images

`NAME.png` is the book's scale in initial crossing times: red under 1, orange under 2, yellow under 4, green under 7,
light blue under 13, dark blue from 13 up (and for pixels still bound at the horizon, 150). Only "red under 1, orange
under 2, darkest over 13" is known; the edges 4 and 7 and the colours between are my choice. `NAME_ramp.png` is the
earlier blue (#2f5a9a, 1 crossing time) to pale yellow (#f3e3a0, the horizon, 150) ramp on log time. Grey is a
failure; white is outside the lens.

## Kernel rules against the Anosova render: criteria, written before the runs

One 100 x 175 render per kernel rule (Fewbody, Closure, EnergyFloor, DistanceFloor, Chazy), f64, radius 0, horizon 150
crossing times, stop on the first escape label, same window as `lens_anosova_rcoll0_f64_100x175`. Per pixel against
that Anosova render, over the pixels inside the lens:
- class match (escape / bound at horizon / failure) as a fraction;
- over pixels both call an escape: the distribution of |ln(t_rule / t_Anosova)|: median, 90th and 99th percentile, and
  the fraction where the rule fires earlier than Anosova.
No threshold: this is a measurement. Expectation, not a gate: the rules fire at different physical states (Fewbody on
the tidal ratio, the floors on energy or distance), so lifetimes differ by a factor, not by chaos alone; the class
match should be high wherever both detect an escape.

## Symmetry and bands (100 x 175 full lens, Anosova rule, f64, radius 0, horizon 150 crossing times)

Run: `region_d_stats symmetry lens_anosova_rcoll0_f64_100x175.raw`; criteria as written at the top of this file.

| mirror | pairs | clean pairs | class match (clean) | class match (rest) | lifetime equal to 1e-9 (clean) | lifetime equal to 1e-9 (rest) |
|---|---|---|---|---|---|---|
| about x = 0 | 6138 | 0 | n/a | 0.9229 (5665/6138) | n/a | 0.5686 (3490/6138) |
| about y = 0 | 6088 | 0 | n/a | 0.9611 (5851/6088) | n/a | 0.7870 (4791/6088) |

No pixel at this resolution has all 8 neighbours within 5 % of its lifetime, so the "clean band" half of the split is
empty: the measurement needs a finer grid than 100 x 175 (not run: a 200 x 350 f64 render takes about half an hour on this machine).
The mirrored pixels' class agrees for 92 % (about x = 0) and 96 % (about y = 0); their lifetimes agree to 1e-9 in 57 %
and 79 %. The mismatch is not tiny rounding of a clean band: the mirror of a pixel is a different float computation
(the chart's `point` is an affine map, the decode builds `eta` and `-eta` through different arithmetic), and the
region is chaotic.

Bands, with the criteria as written (blue = fraction of escapes below the lens's median escape lifetime, 98 canonical
units):
- Spike along x = 0 near the tips, strip |x| <= 0.03, |y| >= 1.4 (68 pixels, 58 escapes): fraction below the median
  0.552 against 0.500 lens-wide. Criterion (>= 0.8 and >= 0.3 above the lens-wide fraction) **not met** at this
  resolution. In crossing times the strip's median is 20.7 against the lens's 17.8; the strip is three pixel columns
  wide, and the spike in the image is about one column, so this strip averages it away. Not tuned.
- Wide fast-escape at the left and right edges, strip |y| <= 0.1, |x| >= 0.85 (144 pixels, 100 escapes, 40 failures):
  fraction below the median 0.930. Criterion **met**. Median lifetime 4.0 crossing times against 17.8 lens-wide;
  32 % of the strip's escapes are under 2 crossing times against 4.4 % lens-wide.

## Tongues and background against the book's picture: criteria, written before the measurements

Question raised on the book-scale recolour: our tongue tips are red/yellow and our background is mostly the darkest
colour, where the book's tongues are solid dark and its background a speckled mix. Which of (1) our time unit, (2) our
legend mapping, (3) a real difference?

(a) Lifetime histograms, in crossing times, in the bands of the book legend (< 1, < 2, < 4, < 7, < 13, >= 13 or still
bound), for three sets of the 100 x 175 f64 Anosova render: the tongue core (|x| <= 0.011, |y| >= 1.0, the two pixel
columns on the axis), the tongue flanks (0.011 < |x| <= 0.05, |y| >= 1.0) and the background (|y| > 0.2, |x| < 0.8,
neither of the others). Reported as counts.
(b) The unit: for each candidate definition of the crossing time (R^1.5, R^1.5/sqrt(3), R^1.5 sqrt(3), the Agekyan and
Anosova tau = G M^2.5 / (2|E|)^1.5), the lens-wide median escape lifetime and the fraction of escapes at or above 13.
The paper's exact formula is not in this checkout: reported as a sensitivity, not as a finding about the paper.
(c) The legend: what the repo's notes record of the book's colour key and of Lehto et al.'s.
(d) Independence: tongue pixels integrated by f32, f64 (both Heggie) and a plain f64 Dormand-Prince (rtol 1e-12) read by
the same rule every 0.4 canonical time units; "confirmed" if the three lifetimes agree within one sample or 5 %, else
"sensitive", which means the pixel's number is not a property of the start.
(e) The escape criterion's clock: Lehto et al. 2008 p. 2 define breakup as the escaper unbound (E >= 0) and at least 1
from both others, earlier than the ratio-100 test used for the lifetime so far. Render the same window under that rule
("breakup"); expectation, not a gate: lifetimes shorter than the Anosova render's, the fraction at or above 13 lower.

## Tongues and background: results

(a) Lifetime in crossing times, 100 x 175 f64 Anosova render, counts per band of the book legend:

| set | pixels | < 1 | < 2 | < 4 | < 7 | < 13 | >= 13 or bound | share >= 13 |
|---|---|---|---|---|---|---|---|---|
| tongue core, |x| <= 0.011, |y| >= 1.0 | 148 | 8 | 4 | 8 | 8 | 4 | 116 | 0.784 |
| tongue flanks, 0.011 < |x| <= 0.05, |y| >= 1.0 | 144 | 0 | 16 | 44 | 84 | 0 | 0 | 0.000 |
| background, |y| > 0.2, |x| < 0.8 | 9128 | 28 | 196 | 436 | 832 | 1572 | 6064 | 0.664 |
| whole lens (124 failures not counted) | 12276 | 100 | 396 | 736 | 1261 | 2004 | 7655 | 0.630 |

At the tips the two axis pixel columns (the core) are dark; the red, orange, yellow and green seen beside them are the
flanks, a smooth nested set of bands of short lifetimes (1.4 to 5.7 crossing times going down from the tip). So our
tongue is a dark core inside coloured bands, and the red tip at the very end is the band outside the core.

(b) The unit. Our crossing time is R^1.5 with G = 1 and masses 1, R the longest side of the initial triangle (1 for most
of the lens), applied to the time in the frame with the pair at unit separation. The paper's exact formula is not in
this checkout, so these are sensitivities of the same escape lifetimes, 11305 escapes:

| crossing time taken as | median unit | median escape lifetime | escapes >= 13 |
|---|---|---|---|
| R^1.5 (used) | 1.000 | 17.8 | 60.2 % |
| R^1.5 / sqrt(3) | 0.577 | 30.8 | 76.2 % |
| Agekyan and Anosova's tau = G M^2.5 / (2 abs(E))^1.5 | 0.559 | 33.0 | 79.3 % |
| R^1.5 sqrt(3) | 1.732 | 10.3 | 41.0 % |

A larger unit than ours (by sqrt(3) or more) is the direction that gives a speckled mix; the natural physical
definitions (one over sqrt(M), the energy-based tau) are smaller and make the picture darker still.

(c) The legend, from the repo's notes (`docs/incoming/2026-10-27_papers/valtonen2016/ch4_maps_entropy_fractals_symbolic.md`,
`docs/incoming/2026-10-25_replication/catalogue.md`), not the page itself, which is not in this checkout: Lehto et al.
2008 Fig. 1: red under 1 crossing time, orange under 2, dark blue over 13, so dark = long. The book's Fig. 4.5: "blue
means short-lived, yellow long-lived", the reverse, and the notes say the book's figures are not Lehto's. Our
`NAME.png` uses Lehto's scale; `NAME_ramp.png` runs blue (short) to yellow (long), the book's direction.

(d) Independent integration of tongue pixels, lifetimes in crossing times:

| pixel (book x, y) | f32 Heggie | f64 Heggie | f64 Dormand-Prince | verdict |
|---|---|---|---|---|
| 48:165 flank (-0.03, 1.56) | 2.94 | 2.94 | 2.92 | confirmed |
| 48:162 flank (-0.03, 1.50) | 3.95 | 3.95 | 3.94 | confirmed |
| 49:168 core (-0.01, 1.62) | 12.55 | 12.55 | 12.55 | confirmed |
| 49:165 core (-0.01, 1.56) | 53.5 | 65.1 | 70.4 | sensitive, all long |
| 50:165 core (0.01, 1.56) | bound at 150 | 97.0 | 29.7 | sensitive, all long |
| 49:159 core (-0.01, 1.44) | 73.7 | 66.0 | 89.1 | sensitive, all long |
| 50:162 core (0.01, 1.50) | | 112.9 (d_min 7e-9) | 35.8 | sensitive, all long |

The flanks are properties of the start. The core's exact lifetime is not (tiny closest approaches, 1e-5 to 1e-9), but
every integrator puts it above 29 crossing times in all but the one confirmed 12.5: the dark core is real, its depth
is not reproducible.

(e) Lehto's breakup rule (E >= 0 and at least 1 from both others), same window, f64, radius 0, horizon 150:
11347 escapes, 805 bound at the horizon (6.56 %), 124 failures; class matches the Anosova render for 99.66 % of
pixels. Over the 11305 pixels both call an escape, |ln(t_breakup / t_Anosova)|: median 0.176, 90th percentile 1.08,
99th 2.32; breakup fires earlier in 98.3 %. The lens-wide median escape lifetime falls from 17.8 to 13.8 crossing
times, and the share at or above 13 from 60.2 % to 51.6 %.

Which of the three. Not the legend mapping: ours follows Lehto's key, and it is a separate matter from the book's
reversed key. The unit moves the answer only if the paper's crossing time is larger than R^1.5, by sqrt(3) or more,
which the natural definitions are not; that is open until the formula is read off the page. The criterion's clock
(breakup against ratio 100) moves it by a fifth in the median and a tenth in the dark share and does not turn it into
a mix. What remains is a real difference at the 50 to 60 % level in the share of lifetimes beyond 13 crossing times,
unexplained by what I can test here; the next candidate is the horizon and the long-lived population's treatment in
the paper, which needs the page.

## Kernel rules against the Anosova render: results

100 x 175 full lens, f64, radius 0, horizon 150 crossing times, stop on the first escape label. Per-pixel agreement over
the 12276 pixels in the lens with the Anosova render (`region_d_stats agree`; criteria as written above). "Class match"
counts escape / bound at horizon / failure; the lifetime columns are over the pixels both call an escape; "rule
earlier" is the fraction of those where the rule's lifetime is below the Anosova render's. The 124 failures are the
same pixels under every rule. No threshold was set or moved.

| rule | escape | bound at horizon | collision | failure | bound fraction | class match with Anosova | both escape | median abs ln ratio | p90 | p99 | rule earlier |
|---|---|---|---|---|---|---|---|---|---|---|---|
| anosova | 11305 | 847 | 0 | 124 | 6.90 % | 1.0000 | 11305 | 0.000 | 0.000 | 0.000 | 0.000 |
| fewbody | 11309 | 843 | 0 | 124 | 6.87 % | 0.9997 | 11305 | 0.035 | 0.193 | 0.515 | 0.964 |
| closure | 9434 | 2718 | 0 | 124 | 22.14 % | 0.8471 | 9431 | 0.465 | 2.003 | 3.028 | 0.061 |
| energy | 11724 | 428 | 0 | 124 | 3.49 % | 0.9659 | 11305 | 0.223 | 1.435 | 2.895 | 0.997 |
| distance | 12130 | 22 | 0 | 124 | 0.18 % | 0.9328 | 11305 | 0.161 | 1.173 | 2.773 | 0.831 |
| chazy | 12060 | 92 | 0 | 124 | 0.75 % | 0.9385 | 11305 | 0.217 | 1.460 | 2.856 | 0.996 |
| breakup | 11347 | 805 | 0 | 124 | 6.56 % | 0.9966 | 11305 | 0.176 | 1.079 | 2.320 | 0.983 |

Reading: Fewbody's label is the Anosova one to 3 % in the median lifetime (it fires a hair earlier in 96 % of pixels);
Lehto's breakup, EnergyFloor, Chazy and DistanceFloor fire earlier than Anosova in most pixels (median factor of
e^0.16 to e^0.22, 90th percentile e^1.1 to e^1.5), so they leave fewer systems bound at the horizon (0.2 to 6.6 %);
Closure is the outlier: it leaves 22 % bound, fires later than Anosova in 94 % of the shared escapes, and matches
the class of only 85 % of pixels. Closure's rule needs the shape to settle, so it does not label long hierarchical
escapes that the others do. Failures are 124 for every rule because they are the f64 march's own (a pixel whose
march fails before any rule is read).

## Inverted legend (third image per render)

`NAME_inverted.png` reverses the book-scale bands: dark blue for lifetimes under 1 crossing time, then light blue (< 2),
green (< 4), yellow (< 7), orange (< 13) and red for 13 and over and for pixels still bound at the horizon. **This legend
is inferred from the match, not read from the book.** The reason: under the breakup, EnergyFloor and Chazy rules the book's
dark wedges (tongues, arc bands) come out in our book-scale images as red, under 1 crossing time, and in the Fig. 4.6
right zoom the book's dark blob near (0.56, 0.93) is our green; so the book's dark blue probably means a quick escape
rather than 13 or more. Nothing in the repo's notes contradicts this: they record the key of Lehto et al.'s Fig. 1
(red short, dark blue long) and the book's Fig. 4.5 note ("blue means short-lived, yellow long-lived"), which is the
same direction as this inversion for blue. All earlier renders were recoloured with it, no re-march.

## Higher-resolution renders (this commit series)

200 x 350 full lens under the Anosova rule and under Lehto's breakup rule, and the Fig. 4.6 right zoom at 300 x 300,
f64, radius 0, horizon 150 crossing times, on all 4 cores of the session (the engine's default leaves one free).
Counts and wall times are in `log.txt` and in the table below as each render finishes.

## 200 x 350 renders (f64, radius 0, horizon 150 crossing times, 4 cores)

Rendered as 50-row strips (a container restart kills a running process; the strips are in `strips/`, each a band of the
same grid with the full grid's pixel centres, joined by `region_d_map stitch`). Counts as in the table above:

| image | rule | escape | bound at horizon | failure |
|---|---|---|---|---|
| `lens_anosova_rcoll0_f64_200x350` full lens | Anosova (Lehto) | 45624 | 3396 (6.91 %) | 120 |
| `lens_breakup_rcoll0_f64_200x350` full lens | Lehto's breakup | 45824 | 3192 (6.50 %) | 124 |

Breakup against Anosova, pixel by pixel: class match 0.9958; over the 45620 pixels both call an escape, |ln(t_breakup /
t_Anosova)| median 0.167, 90th percentile 1.09, 99th 2.37, breakup earlier in 98.1 %. These match the 100 x 175 numbers
(0.9966, 0.176, 1.08, 2.32, 98.3 %).

Measurements on the 200 x 350 Anosova render with the criteria written at the top of this file:
- Mirror symmetry: class match of mirrored pixels 0.932 about x = 0 and 0.989 about y = 0; lifetimes equal to 1e-9 for
  56.6 % and 92.7 %. The clean-pair split is still empty (no pixel has all 8 neighbours in its class within 5 %), so the
  clean/rest comparison is not available at this resolution either.
- Spike strip (|x| <= 0.03, |y| >= 1.4, 388 pixels, 374 escapes): 0.738 of its escapes are below the median (97.6
  canonical units) against 0.500 lens-wide. The criterion (>= 0.8 and >= 0.3 above) is **not met**, though it is closer
  than at 100 x 175 (0.552).
- Edge strip (|y| <= 0.1, |x| >= 0.85, 600 pixels, 465 escapes): 0.944. Criterion **met**.

| `zoom46_anosova_rcoll0_f64_300x300` x [0.40, 0.60], y [0.90, 1.10] (Fig. 4.6 right) | Anosova | 81743 | 8255 (9.17 %) | 2 |

(The zoom's row belongs to the table above: 90000 pixels, all inside the lens, on 4 cores in 6 strips.)

## Raw files and strips are not committed

The `.raw` per-pixel files and the `strips/` folder were removed from the repository (they are in `.gitignore`). They are
regenerated by the commands in `log.txt`: each `region_d_map ...` line there is the exact command of one render, and a
`stitch` line joins the 50-row strips of the 200 x 350 and 300 x 300 renders (`region_d_map stitch OUTBASE 150 STRIP...`).
`region_d_stats` reads the raw files, so the measurements above need them regenerated first. The images, this README,
the log and `diagnosis/` are kept.

## Notes after review

- The edge strip's 0.930 (100 x 175) and 0.944 (200 x 350) are fractions of its escapes; its failures (40 of 144 pixels
  at 100 x 175) are left out. Failures near a close approach are plausibly fast escapes. Counting the 40 failures with the
  100 escapes, the fraction is 93/140 = 0.66 if none of them is below the median and 133/140 = 0.95 if all are, so the
  criterion (0.8) is met only if most of the failures are fast escapes; the reported "met" rests on the escapes alone.
- The band split above takes its median and the "below the median" comparison on canonical time, not on crossing times
  (the pictures are in crossing times, and the factor varies by pixel from 0.15 to 0.25). The crossing-time medians are
  quoted beside it (20.7 against 17.8 at 100 x 175); the split itself was not re-run in crossing times.
- The Anosova criterion (`elements`, `escaped`) and the breakup rule live in the example and have no unit test; the
  separation-against-|a| mistake was caught by measuring pixels (`diagnosis/`), not by a test.
