## Traces on a blend: P2, P4 and P3

Full run of `crates/engine/tests/trace_measurements.rs` (`TRACE_FULL=1 TRACE_REPORT_OUT=<path> cargo test -p engine --release --test measurements trace_ -- --nocapture`), on a Linux x86 container, not the Mac: the P3 times are owed on the Mac. Reported, never gates; the criteria are in the test's header.

### latent to shape sphere

32 traces, 8224 vertices.

**P2** (jump between the end and the end ± 1e-6; fraction of width, then px at 512 / 1024 / 1920)

- s = 0 vs 1e-6: 8224 of 8224 vertices placed at both; median 6.056e-1 (310.0775 / 620.1549 / 1162.7905 px), worst 8.327e-1 (426.3360 / 852.6719 / 1598.7599 px); 8224 over 1 px at 1920; end residual: 0 vertices on the image (within 2.84e-14), their worst jump NaN; EXPLAINED DIVERGENCE
- s = 0 read by the nearest point vs 1e-6: 8224 of 8224 vertices placed at both; median 2.639e-7 (0.0001 / 0.0003 / 0.0005 px), worst 5.020e-7 (0.0003 / 0.0005 / 0.0010 px); 0 over 1 px at 1920; end residual: 0 vertices on the image (within 2.84e-14), their worst jump NaN; PASS
- s = 1 vs 1 − 1e-6: 8224 of 8224 vertices placed at both; median 1.026e-6 (0.0005 / 0.0011 / 0.0020 px), worst 1.865e-6 (0.0010 / 0.0019 / 0.0036 px); 0 over 1 px at 1920; end residual: 0 vertices on the image (within 2.84e-14), their worst jump NaN; PASS

**Unplaced, by outcome**

- s = 0: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned
- s = 1e-6: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned
- s = 1: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned
- s = 0.25: 8224 vertices: 8216 placed, 0 placed not finite, 8 left, 0 ill-conditioned
- s = 0.5: 8224 vertices: 8185 placed, 0 placed not finite, 39 left, 0 ill-conditioned
- s = 0.75: 8224 vertices: 8223 placed, 0 placed not finite, 1 left, 0 ill-conditioned

**P4** (gaps between neighbouring vertices, fraction of width)

- end A (s = 0): 8192 gaps; min 0.000e0, median 5.902e-5, p90 3.492e-4, p99 1.088e-3, max 1.260e-3; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000
- end B (s = 1): 8192 gaps; min 0.000e0, median 5.551e-17, p90 2.220e-16, p99 2.483e-16, max 3.511e-16; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000
- blend s = 0.25: 8216 of 8224 vertices placed (0 at a fold); 8178 gaps; min 0.000e0, median 1.841e-10, p90 2.258e-4, p99 4.927e-4, max 1.611e-1; share over 8 px at 512 / 1024 / 1920: 0.0002 / 0.0002 / 0.0002; residual median 1.099e0, worst 1.480e0; UNEXPLAINED
  - each vertex alone from 25 seeds: 8192 gaps, max 1.791e-1, share over 8 px at 512 / 1024 / 1920: 0.0034 / 0.0034 / 0.0034; 134 vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median 0.0e0, max 5.1e-3); 2 gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median 2.2e-4, max 2.2e-4 over its own residual
- blend s = 0.5: 8185 of 8224 vertices placed (0 at a fold); 8118 gaps; min 0.000e0, median 2.310e-11, p90 2.399e-4, p99 5.723e-4, max 2.838e-1; share over 8 px at 512 / 1024 / 1920: 0.0005 / 0.0005 / 0.0006; residual median 9.153e-1, worst 1.554e0; UNEXPLAINED
  - each vertex alone from 25 seeds: 8192 gaps, max 2.474e-1, share over 8 px at 512 / 1024 / 1920: 0.0005 / 0.0005 / 0.0009; 0 vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median 0.0e0, max 1.4e-15); 4 gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median -1.1e-2, max 1.3e-2 over its own residual
- blend s = 0.75: 8223 of 8224 vertices placed (0 at a fold); 8190 gaps; min 0.000e0, median 1.572e-10, p90 6.993e-5, p99 2.499e-4, max 2.981e-4; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000; residual median 1.064e0, worst 1.543e0; PASS
  - each vertex alone from 25 seeds: 8192 gaps, max 2.552e0, share over 8 px at 512 / 1024 / 1920: 0.0195 / 0.0195 / 0.0195; 295 vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median 0.0e0, max 2.4e-1); 0 gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median NaN, max NaN over its own residual
- end A residual: median 3.551e0, worst 4.743e0
- end B residual: median 1.352e0, worst 2.005e0

### (L_z, E) to shape sphere

32 traces, 8224 vertices.

**P2** (jump between the end and the end ± 1e-6; fraction of width, then px at 512 / 1024 / 1920)

- s = 0 vs 1e-6: 2161 of 8224 vertices placed at both; median 7.371e-2 (37.7384 / 75.4768 / 141.5191 px), worst 6.290e-1 (322.0228 / 644.0457 / 1207.5856 px); 2161 over 1 px at 1920; end residual: 0 vertices on the image (within 2.84e-14), their worst jump NaN; UNEXPLAINED
- s = 0 read by the nearest point vs 1e-6: 1836 of 8224 vertices placed at both; median 7.934e-6 (0.0041 / 0.0081 / 0.0152 px), worst 7.193e-1 (368.3039 / 736.6078 / 1381.1397 px); 87 over 1 px at 1920; end residual: 0 vertices on the image (within 2.84e-14), their worst jump NaN; UNEXPLAINED
- s = 1 vs 1 − 1e-6: 8224 of 8224 vertices placed at both; median 5.885e-7 (0.0003 / 0.0006 / 0.0011 px), worst 5.939e-7 (0.0003 / 0.0006 / 0.0011 px); 0 over 1 px at 1920; end residual: 0 vertices on the image (within 2.84e-14), their worst jump NaN; PASS

**Unplaced, by outcome**

- s = 0: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned
- s = 1e-6: 8224 vertices: 2161 placed, 0 placed not finite, 6063 left, 0 ill-conditioned
- s = 1: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned
- s = 0.25: 8224 vertices: 3396 placed, 0 placed not finite, 4828 left, 0 ill-conditioned
- s = 0.5: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned
- s = 0.75: 8224 vertices: 8224 placed, 0 placed not finite, 0 left, 0 ill-conditioned

**P4** (gaps between neighbouring vertices, fraction of width)

- end A (s = 0): 8192 gaps; min 0.000e0, median 2.465e-5, p90 1.795e-3, p99 2.978e-3, max 2.997e-3; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000
- end B (s = 1): 8192 gaps; min 0.000e0, median 1.110e-16, p90 1.241e-16, p99 2.289e-16, max 2.289e-16; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000
- blend s = 0.25: 3396 of 8224 vertices placed (0 at a fold); 2900 gaps; min 2.052e-7, median 1.642e-4, p90 5.843e-4, p99 1.429e-1, max 1.760e-1; share over 8 px at 512 / 1024 / 1920: 0.0110 / 0.0110 / 0.0110; residual median 7.963e-1, worst 8.194e-1; UNEXPLAINED
  - each vertex alone from 25 seeds: 3456 gaps, max 7.849e0, share over 8 px at 512 / 1024 / 1920: 0.0463 / 0.0463 / 0.0463; 195 vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median 0.0e0, max 2.1e-2); 32 gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median 4.1e-2, max 4.1e-2 over its own residual
- blend s = 0.5: 8224 of 8224 vertices placed (0 at a fold); 8192 gaps; min 0.000e0, median 1.067e-7, p90 2.271e-4, p99 3.382e-4, max 3.459e-4; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000; residual median 7.396e-1, worst 7.520e-1; PASS
  - each vertex alone from 25 seeds: 8192 gaps, max 3.459e-4, share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000; 0 vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median 0.0e0, max 2.2e-16); 0 gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median NaN, max NaN over its own residual
- blend s = 0.75: 8224 of 8224 vertices placed (0 at a fold); 8192 gaps; min 0.000e0, median 2.120e-8, p90 4.579e-5, p99 6.892e-5, max 7.036e-5; share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000; residual median 1.106e0, worst 1.118e0; PASS
  - each vertex alone from 25 seeds: 8192 gaps, max 1.961e-3, share over 8 px at 512 / 1024 / 1920: 0.0000 / 0.0000 / 0.0000; 8224 vertices where the 25 seeds find a residual lower by over 1e-6 (the difference: median 2.4e-2, max 3.0e-2); 0 gaps over 8 px at 512 in the continuation, each vertex shown by the previous point costs a relative excess of median NaN, max NaN over its own residual
- end A residual: median 1.227e0, worst 1.233e0
- end B residual: median 1.479e0, worst 1.490e0

### P3: time to place a trace on a blend frame, s = 0.5

- latent to shape sphere: 5000 vertices (4690 placed), slowest of 5 warm runs 2.6924 s, 538.5 µs per vertex (one thread; no pass line)
- (L_z, E) to shape sphere: 5000 vertices (5000 placed), slowest of 5 warm runs 1.0173 s, 203.5 µs per vertex (one thread; no pass line)
