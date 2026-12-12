# TASK-M4-30 — The header records "Off" only for drivers measured, otherwise wgpu's path with "driver unverified"

- **Milestone:** M4
- **Depends on:** TASK-M4-03
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
`crates/engine/src/compute.rs`:58 has `Api::Vulkan => Some(all(StageMode::Off))`, a table entry: nothing observes the driver. The header records wgpu's path and withholds the claim about the driver unless it has been measured.

## References
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5. The artefact: one file, plain text, readable by the sender"
- `docs/contracts/principia_parity_contract.md` § "4. Tolerance — and the cross-backend reality"

## Deliverables
- The measured list beside the header code, with its definition: which runs qualify, what keys an entry (adapter name, driver version, or both), each entry naming its run; Metal and lavapipe are the first candidates, on CI's runs.
- `crates/engine/src/compute.rs` and `crates/engine/src/contract/fast_math.rs`: the header reads the adapter's identity, and records "Off", or wgpu's path with "driver unverified"; `fast_math.rs`:24's doc says what it records.
- `crates/validation/src/gpu.rs`:978-979: "on every backend" narrowed to the two named jobs. `crates/validation/tests/compute_fast_math.rs`:3-4 says the same: to change.

## Acceptance tests
- `cargo test -p engine session_header_driver` — a listed driver reads its measured mode; an unlisted adapter identity, injected, reads wgpu's path with "driver unverified", the setting as asked for unchanged; a header missing the word fails to parse; the browser build's "unknown" is unchanged; control: a header that writes "Off" for an unlisted driver fails.
- `cargo test -p engine session_header_fast_math` — the existing header cases still pass on Metal and lavapipe: the header carries the compute math mode asked for and the compute, vertex and fragment modes as compiled.
- Review checklist (physics reviewer) — the list's definition; no entry without its run.

## Notes
- "Driver unverified" is the header's word for a driver not measured (the cross-backend check's "not run"), and not its "unverified, not supported", which only a measured failure earns. This is no `StageMode::Unknown`, and the Run window's control stays enabled; the browser's "unknown" is separate. The header is a report of the mode as compiled: the cache key carries the adapter, driver and module identity (TASK-M4-49), so nothing downstream relies on the driver's mode for agreement across devices.
- A driver measured to fail is not listed.
- The Windows runner's `win-vulkan` reports, and does not assert, the compute fast-math probe's six tests and its qa's, and `compute_fast_math_header_is_the_dispatch` where this task's adapter handling makes it pass, through the `win-reported` and `win-asserted` profiles of `.config/nextest.toml` and the reporting steps of `.github/workflows/win-gpu.yml`. When this task lands, each test its scoping makes pass on that card goes back to an ordinary asserting step: it leaves both profiles' lists, and `xtask/tests/ci_self_hosted.rs`'s `REPORTED` list, in this task's pull request.
