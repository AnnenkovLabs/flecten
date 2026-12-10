# Lens: tests

Find where the change is not actually verified, and where verification was weakened.

Trace:

- For each behavior the change adds or alters, find the test that would fail if that behavior were broken. A test that still passes with the implementation deleted or inverted verifies nothing.
- Bug fixes: is there a test that fails without the fix?
- Assertions: tests that assert on mocks instead of results, snapshot updates that accept a changed output without explanation, error paths that are never exercised.
- Gate integrity: edits to tests, snapshots, lint or type configuration, CI steps, coverage thresholds, and skip or only markers. A change that makes a failing check pass by relaxing the check is a finding, and a serious one.
- Tests that depend on time, order, network, or shared state and will fail intermittently.

Raise a missing test only for behavior with a real consequence if it regresses, and name the case that should be covered.

Leave alone: coverage percentages, test style, requests to test trivial code, and areas that evidently have no test harness, unless the project rules require tests.
