# Contributing to PushLoon

Use the Rust toolchain pinned in `rust-toolchain.toml` and run the [development checks](README.md#develop). Build a release binary with `cargo build --locked --release`. When changing CI, validate `.github/workflows/ci.yml` with [actionlint](https://github.com/rhysd/actionlint).

PushLoon is one Cargo package with a library and binary.

| Code | Responsibility |
| --- | --- |
| `src/parse.rs` | Convert YAML and JSON into validated trigger and event types |
| `src/model.rs` | Represent event facts, filters and supported path patterns |
| `src/evaluate.rs` | Apply trigger rules and return a decision with structured evidence |
| `src/input.rs` | Discover and load local files and attach paths to diagnostics |
| `src/main.rs` and `src/output.rs` | Parse CLI arguments and render the forecast |

The evaluator receives typed inputs and does no I/O. Event-specific filters come from the matching `on` entry. A known mismatch makes the conjunction false. An unknown applies only when no check establishes a mismatch. Keep structured reason codes and evidence independent of terminal wording. Consider consumers of the versioned JSON when changing those fields.

## Dependencies

- `serde` and `serde_json` provide strict typed scenario decoding and ordered report serialization.
- `serde-saphyr` handles YAML tokenization, string keys such as `on`, duplicate detection and parsing budgets. Only deserialization is enabled. The crate handles YAML syntax while PushLoon handles GitHub's trigger rules.
- `clap` provides argument parsing, usage errors, help and version flags. Color support is disabled.
- `tempfile` isolates filesystem tests. `proptest` checks properties such as file-order independence and refinement of unknown facts. Both are test dependencies.

Keep `Cargo.lock` checked in and use locked builds in CI. The forecast uses only local input and the standard filesystem APIs.

## Behavioral changes

Use the [GitHub workflow syntax](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax) and [GitHub event definitions](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows) to corroborate changes.

The integration suite invokes the compiled CLI for every checked-in scenario. `fixtures/forecast/expected.json` is the independent oracle for the decisions. Keep it out of production code. If an existing expectation is wrong, cite the behavior that justifies the change and add a regression case that makes the distinction clear.
