#!/usr/bin/env bash
# Prints which GPU shards this run needs: `run`, whether any; `kernel`, whether the kernel's build reads what changed;
# and `shards`, gpu-shard's matrix entries as JSON. Without BASE_REF (push, schedule, dispatch) it's every shard. On a
# pull request it's every shard when its diff against origin/$BASE_REF touches one of `paths`, git pathspecs, or one of
# `host`, the code that runs the kernel (without the kernel's build), else the render controls alone when it
# touches crates/render, else none.
# `paths` covers every entry of kernel_cache::INPUTS (xtask/tests/ci_gpu_kernel.rs).
set -euo pipefail

paths=(
  .cargo/config.toml
  Cargo.lock
  Cargo.toml
  crates/kernel
  crates/ledger/Cargo.toml
  crates/ledger/build.rs
  crates/ledger/data
  crates/ledger/src
  crates/ledger/wgsl
  crates/engine/src/variants.rs
  crates/render/wgsl
  rust-toolchain.toml
  xtask/rust-gpu-backend.lock
  'xtask/src/build_kernel*'
  xtask/src/kernel_cache.rs
  .github/scripts/gpu_touch.sh
  .github/workflows/ci.yml
)

# The engine's GPU host side, which dispatches the kernel and reads its buffers back: a change here can break CPU/GPU
# agreement while the kernel's build stays the same. And the parity suite, which only these shards run.
host=(
  crates/engine/src/bringup.rs
  crates/engine/src/compute.rs
  crates/engine/src/compute
  crates/engine/src/decode_dispatch.rs
  crates/engine/src/dispatch
  crates/engine/src/flat_grid.rs
  crates/engine/src/gpu.rs
  crates/engine/src/inspector/gpu_trace.rs
  crates/engine/src/prebake.rs
  crates/engine/src/quadtree/device.rs
  crates/engine/src/quadtree/gpu.rs
  crates/validation/src/parity
  crates/validation/src/three_arm.rs
  crates/validation/tests/gpu_kernel
  fixtures/gates/parity_fixtures
)

render='{"name": "controls render", "controls": "render"}'
shards=(
  '{"name": "suites 1/2, controls kernel", "slice": 1, "controls": "kernel", "save": true}'
  '{"name": "suites 2/2, golden, controls ledger, prin", "slice": 2, "controls": "ledger,prin", "golden": true}'
  '{"name": "controls xtask", "controls": "xtask"}'
  '{"name": "controls validation", "controls": "validation"}'
  '{"name": "controls engine", "controls": "engine"}'
  "$render"
)

# answer <kernel> [<shard>...]
answer() {
  local kernel=$1 run=true IFS=,
  shift
  if [ $# -eq 0 ]; then run=false; fi
  echo "run=$run"
  echo "kernel=$kernel"
  echo "shards=[$*]"
}

if [ -z "${BASE_REF:-}" ]; then
  answer true "${shards[@]}"
  exit
fi
# A rename counts as its old path too.
changed() {
  git diff --name-only --no-renames "origin/$BASE_REF...HEAD" -- "$@"
}
# Taken before they are tested, so a failing diff fails the job.
kernel_changed=$(changed "${paths[@]}")
host_changed=$(changed "${host[@]}")
render_changed=$(changed crates/render)
if [ -n "$kernel_changed" ]; then
  answer true "${shards[@]}"
elif [ -n "$host_changed" ]; then
  answer false "${shards[@]}"
elif [ -z "$render_changed" ]; then
  answer false
elif [ "$BASE_REF" = main ]; then
  answer false "$render"
else
  # Into another branch, whose own kernel changes this diff leaves out: changing the base to main starts no new run.
  answer false "${shards[@]}"
fi
