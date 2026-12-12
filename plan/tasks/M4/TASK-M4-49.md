# TASK-M4-49 — The tile cache key carries the adapter, driver and module identity

- **Milestone:** M4
- **Depends on:** none
- **Reviewers:** code, qa
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
A cached or persisted tile is reused only on the backend, device, driver and compiled module that wrote it, so a driver update or a
rebuilt module cannot seam a cached field: GPU-against-itself agreement is exact on one device only.

## References
- `docs/design/principia_one_march.md` § "Speed first on the GPU, error measured"

## Deliverables
- The cache key gains the backend (the CPU, or the GPU adapter), the adapter's name and vendor, the driver's version
  and the module's hash. The web build keys on what WebGPU reports: the adapter info's vendor and architecture and the
  module's hash, with the driver unknown.
- This task is the one owner of device identity in the key; TASK-M5-06's signature and TASK-M4-08's cache key take it
  from here.

## Acceptance tests
- A key differs when any of the four changes (a CPU payload never serves a GPU view, nor the reverse); control: a key without the driver's version reuses a tile across a
  driver change and fails.
