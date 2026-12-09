//! The helpers and checks the GPU harness tests share with their controls, so each control runs the check it controls, not a copy of it. The shader text is shared too, as an input the test and its controls both need.

use std::process::{Command, Output};
use validation::gpu::{AdapterInfo, GpuHarness, BACKEND_VAR};
use validation::spawn::Spawn;

pub fn harness() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

/// Index of the first differing word, compared as full 32-bit words (no mask; pitfalls §9), lengths included.
pub fn diff_at(a: &[u32], b: &[u32]) -> Option<usize> {
    if a.len() != b.len() {
        return Some(a.len().min(b.len()));
    }
    (0..a.len()).find(|&i| a[i] != b[i])
}

/// Runs the `child_body` body `test` in a child process with the given environment changes.
pub fn child(test: &str, env: &[(&str, Option<&str>)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_child_body"));
    cmd.arg(test.strip_prefix("child_body_").expect("a child_body body"));
    for (k, v) in env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    cmd.timed_output().expect("child_body ran")
}

/// The child's marker line, from `tag` to the end of its line (the child may print before it).
pub fn marker(t: &str, tag: &str) -> String {
    let at = t
        .find(tag)
        .unwrap_or_else(|| panic!("child printed no {tag}: {t}"));
    t[at..].lines().next().unwrap_or_default().to_string()
}

pub fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

pub fn open_with(value: Option<&str>) -> String {
    let o = child("child_body_open_harness", &[(BACKEND_VAR, value)]);
    let t = text(&o);
    assert!(o.status.success(), "child crashed: {t}");
    marker(&t, "QA_OPEN_")
}

/// The backend an unset `PRIN_GPU_BACKEND` selects on this platform, as the variable names it.
pub fn platform_default() -> &'static str {
    if cfg!(target_os = "macos") {
        "metal"
    } else {
        "vulkan"
    }
}

pub fn first_draw(t: &str) -> String {
    marker(t, "QA_FIRST_DRAW")
}

/// `gpu_harness_identity_round_trips_2_16_words_bit_exact`'s check.
pub fn check_bit_exact(input: &[u32], out: &[u32], on: &AdapterInfo) {
    assert_eq!(
        diff_at(input, out),
        None,
        "identity is not bit-exact on {on}"
    );
}

/// `gpu_harness_round_trips_lengths_off_the_workgroup_size`'s check.
pub fn check_length(len: usize, input: &[u32], out: &[u32]) {
    assert_eq!(diff_at(input, out), None, "identity failed at length {len}");
}

/// `gpu_harness_binds_several_inputs_in_order`'s check.
pub fn check_sub(want: &[u32], got: &[u32]) {
    assert_eq!(
        diff_at(want, got),
        None,
        "a - b is wrong: inputs bound out of order or lost"
    );
}

/// `gpu_harness_sees_extractbits_sign_extension_at_every_width`'s check at a width below 32, word `i`.
pub fn check_overloads_differ(s: u32, u: u32, w: u32, i: usize) {
    assert_ne!(
        s, u,
        "i32 and u32 overloads agree at width {w} on a bit-31 word {i}"
    );
}

/// `gpu_backend_env_governs_harness_new`'s check that `value` is refused.
pub fn check_refused(value: Option<&str>, line: &str) {
    assert!(
        line.starts_with("QA_OPEN_ERR"),
        "{BACKEND_VAR}={value:?} opened a device: {line}"
    );
}

/// `prop_seed_printed_and_rerun_through_the_environment`'s check.
pub fn check_same_draw(first: &str, again: &str) {
    assert_eq!(
        first, again,
        "the printed seed did not reproduce the failing case"
    );
}

/// `prop_shared_config_runs_256_cases_marked_provisional`'s check on the counted cases.
pub fn check_ran_256(n: u32) {
    assert_eq!(n, 256, "prop::run did not run the 256 cases");
}

/// The identity kernel of `gpu_harness_identity_round_trips_2_16_words_bit_exact` and
/// `gpu_harness_round_trips_lengths_off_the_workgroup_size`, with the faulty entry points their controls dispatch.
pub const IDENTITY: &str = r"
@group(0) @binding(0) var<storage, read> input: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;
@compute @workgroup_size(64)
fn identity(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&input)) { output[id.x] = input[id.x]; }
}
// Control: flips bit 0 of word 12345 (a low-bit fork, the bits a mask would hide).
@compute @workgroup_size(64)
fn flip_low_bit(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&input)) { output[id.x] = input[id.x] ^ select(0u, 1u, id.x == 12345u); }
}
// Control: never writes the last word.
@compute @workgroup_size(64)
fn skip_last(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x + 1u < arrayLength(&input)) { output[id.x] = input[id.x]; }
}
";

/// `gpu_harness_binds_several_inputs_in_order`'s kernel: `out = a - b`.
pub const SUB: &str = r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read> b: array<u32>;
@group(0) @binding(2) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn sub(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&a)) { out[id.x] = a[id.x] - b[id.x]; }
}
";

/// `gpu_harness_sees_extractbits_sign_extension_at_every_width`'s two `extractBits` overloads, at a width per word.
pub const EXTRACT: &str = r"
@group(0) @binding(0) var<storage, read> word: array<u32>;
@group(0) @binding(1) var<storage, read> width: array<u32>;
@group(0) @binding(2) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn as_i32(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&word)) {
        let w = width[id.x];
        out[id.x] = bitcast<u32>(extractBits(bitcast<i32>(word[id.x]), 32u - w, w));
    }
}
@compute @workgroup_size(64)
fn as_u32(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&word)) {
        let w = width[id.x];
        out[id.x] = extractBits(word[id.x], 32u - w, w);
    }
}
";

/// `gpu_harness_keeps_a_signed_zero`'s kernel: the integer-built f32 of a `log16` code (the payload decoder's form:
/// code 0 is a zero whose sign is bit 15, a code `c >= 1` the f32 whose bits are `(c - 1 + 7936) << 15`), written
/// back as its bits. `keep` is the property, `drop_sign` the control: `abs` clears the sign, as a compile that treats
/// zeros alike would.
pub const SIGNED_ZERO: &str = r"
@group(0) @binding(0) var<storage, read> input: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;
fn log16(h: u32) -> f32 {
    let code = h & 0x7fffu;
    let sign = (h & 0x8000u) << 16u;
    return select(bitcast<f32>(sign | ((code - 1u + 7936u) << 15u)), bitcast<f32>(sign), code == 0u);
}
@compute @workgroup_size(64)
fn keep(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&input)) { output[id.x] = bitcast<u32>(log16(input[id.x])); }
}
@compute @workgroup_size(64)
fn drop_sign(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&input)) { output[id.x] = bitcast<u32>(abs(log16(input[id.x]))); }
}
";

/// The f32 bits of the `log16` code `h`, computed on the host.
pub fn log16_bits(h: u32) -> u32 {
    let (code, sign) = (h & 0x7fff, (h & 0x8000) << 16);
    if code == 0 {
        sign
    } else {
        sign | ((code - 1 + 7936) << 15)
    }
}

/// Every `log16` code, both signs, run through `entry` of [`SIGNED_ZERO`]: the first word whose bits differ from the
/// host's, as `(code, got, want)`.
pub fn first_signed_zero_miss(h: &GpuHarness, entry: &str) -> Option<(u32, u32, u32)> {
    let codes: Vec<u32> = (0..1 << 16).collect();
    let got = h.run_wgsl(SIGNED_ZERO, entry, &[&codes]);
    codes
        .iter()
        .zip(&got)
        .map(|(&c, &g)| (c, g, log16_bits(c)))
        .find(|&(_, g, w)| g != w)
}
