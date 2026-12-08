# TASK-M0-74 — Duplicate tests removed from the engine and validation crates

## Goal
After the test-file folds and the binary merges, no two tests in a crate share a name, and no two tests run the same
check under different names. Tests whose bodies are identical become one test that keeps every control arm; tests
with one name and different checks are renamed for what they check; a test whose check another covers as strictly
goes. The set of properties guarded never shrinks, and every test keeps its own control.

## Touches
`crates/engine` and `crates/validation` test files only: no new test file, no new test binary.

## Tests
`cargo xtask controls --list --package engine` and `--package validation` show each test with its own controls and
no shared test name; the touched crates' tests pass with and without `--features controls`.
