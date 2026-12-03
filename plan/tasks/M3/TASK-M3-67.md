# TASK-M3-67 — After M2: the trajectory interface on the real integrator, and the outcome-class arms of the conversions

- **Milestone:** M3
- **Depends on:** TASK-M2-82, TASK-M2-64, TASK-M2-65, TASK-M3-17, TASK-M3-19, TASK-M3-40
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~250 lines, the tests included

## Goal
After M2's gate: the real integrator plugs into the trajectory interface as a provider, at R-565's fixed sync quantum, and the outcome-class arms M2 couldn't read pass on integrated outcomes: R-894's consolidation and R-900's saved-file conversion keep each case's outcome class.

## References

## Deliverables
- The default integrator as a trajectory-interface provider.
- The outcome-class arms of `path_canonical_conversion` and the saved-file conversion, on integrated runs.

## Acceptance tests
- `cargo test -p engine trajectory_interface_integrator` and `cargo test -p engine -- path_canonical_conversion_outcome saved_file_stage2_outcome` — the interface's tests re-run with the default integrator as provider; every changed or converted case's outcome class equal on integrated runs, the excluded set near the landmarks stated; controls: a provider whose row reads between boundaries fails, a conversion that flips a class fails.

## Notes
- New with R-916 and R-918 (9 Nov 2026), from F5. Waits for M2's gate.
- Depends on TASK-M3-40 because the Goal's provider runs at R-565's fixed sync quantum, which TASK-M3-40 builds.
