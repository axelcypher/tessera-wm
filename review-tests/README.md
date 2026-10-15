# Reviewer tests (archive)

The test files the independent reviewers wrote for their reports in
[`docs/reviews/`](../docs/reviews/README.md), kept unchanged as evidence for those reports. The
file name names the report (`phase-3-attempt-3.rs` belongs to `phase-3-attempt-3.md`).

* **Not part of the build:** no crate includes these files, CI does not compile or run them,
  and they refer to the code, paths and commits of the time of their review. Some tests
  (`*_bug`, or ones described as failing in the report) are meant to fail on the reviewed
  commit: they document a finding.
* **How to run one:** the comment at the top of each file says where to include it temporarily
  (for example as a child module of a crate's test harness).
* **Adopted versions:** the tests that became part of the test suite, adjusted to the current
  code, live in the crates: `crates/*/tests/review_*.rs` and the `rv*_` / `review*` tests inside
  the crates (e.g. `crates/core/src/wm/tests_rv4.rs`). Those run in CI.
