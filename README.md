# PushLoon

**Know before you push.** Preview which GitHub Actions workflows a change would trigger and see the rule behind each decision.

PushLoon reads local workflow files and one event scenario. It forecasts workflow trigger eligibility offline. The compiled CLI needs only those files and never executes Actions jobs or commands.

## Get started

Install Rust with [rustup](https://rustup.rs/) and ensure a system linker is available. Build from a clone of this repository. The repo pins stable Rust 1.101.0. The first build may download the toolchain and dependencies.

```sh
git clone https://github.com/fderuiter/pushloon.git
cd pushloon
cargo run --locked -- forecast \
  --workflows fixtures/forecast/workflows \
  --scenario fixtures/forecast/scenarios/docs.json
```

```text
Forecast for pull_request
TRIGGER  "review.yaml"
         Activity "opened" is a default pull request activity.
SKIP     "verify.yml"
         The changed file does not match ["src/**"].

1 trigger · 1 skip · 0 unknown
```

For a reusable binary, run `cargo install --locked --path .` from the clone. Run `pushloon --help`, `pushloon --version`, or `pushloon forecast --help` to explore the CLI. Forecasts and diagnostics use plain text, including when `NO_COLOR` is set.

## Forecast your change

Point `--workflows` at your workflow directory and write a scenario such as `pr.json`.

```json
{
  "event": "pull_request",
  "action": "opened",
  "base": "main",
  "head": "feature/checkout",
  "files": ["docs/setup.md", "src/cart.rs"]
}
```

```sh
pushloon forecast --workflows .github/workflows --scenario pr.json --json
```

For a branch push, set `event` to `push` and supply `branch`. Use short branch names and repository-relative file paths with forward slashes. Paths can contain spaces or Unicode. Omit a fact or use `null` if it is unavailable. Use `"files": []` when the comparison found no changed files. The file list should represent the comparison you want to forecast. See the [scenario examples](fixtures/forecast).

A forecast is `trigger` when the applicable rules match, `skip` when a rule definitively fails, and `unknown` when the available evidence is insufficient. A definitive mismatch takes precedence over an unknown rule. If a skipped workflow supplies a required check, the PR can be blocked while GitHub waits for the check. [GitHub's required-check guidance](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)

## Compatibility

| Area | Supported in Milestone 1 | Outside this milestone |
| --- | --- | --- |
| Discovery | Immediate regular UTF-8 `.yml` and `.yaml` files in filename order | Directory recursion, file symlinks |
| Events | Scalar, sequence and mapping `on`. Branch `push` and `pull_request` with default `opened`, `synchronize`, `reopened` activities | Tag push scenarios, custom `types`, other events |
| Branches | Case-sensitive positive literals, against the pushed branch or PR base. A push config with tag filters alone excludes branch pushes. | Branch globs, escapes, negation and `branches-ignore` |
| Paths | Case-sensitive positive literals and root-relative `directory/**`, including nested descendants. One matching changed file satisfies the list. | Other globs, escapes, ordered exclusions and `paths-ignore` |
| Comparison | Supplied changed files, including known-empty and unavailable lists | Local Git comparison, GitHub diff limits and fallbacks |
| Workflow behavior | Event, activity, branch and path eligibility | Job or step behavior, commit-message skips, GitHub-side settings, fork approvals and PR mergeability |

Unsupported rules on a declared event yield `unknown` unless an independent mismatch settles the forecast. GitHub applies the empty-diff rule to path-filtered workflows, including those using `paths-ignore`. A workflow that omits the scenario's event skips. An unfiltered workflow can trigger with unavailable branch or file facts when the event and any applicable activity match. [GitHub workflow syntax](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax) · [GitHub event definitions](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows)

Inputs are single-document UTF-8 files up to 1 MiB each. Workflow parsing validates YAML and the supported trigger configuration. Filter lists use non-empty sequences of strings. YAML merge keys, duplicate keys and unsupported tags are rejected. Parsing limits bound YAML nesting and expansion. Job definitions and other workflow-level fields are outside forecast validation. The CLI expects stable input files for the duration of a run.

See the [roadmap](ROADMAP.md) for local Git comparison, expanded trigger syntax, job analysis, required checks and historical replay.

## JSON and exit codes

`--json` prints one newline-terminated JSON object with `schema_version` currently set to `1`, the scenario `event`, and a filename-ordered `workflows` array. Each entry contains its `file`, `decision`, and ordered `checks`. A check includes a machine-readable `rule`, `status` (`match`, `mismatch`, or `unknown`), and `reason`. Its remaining fields capture evidence for that rule, such as the PR base, the configured patterns, or a matching file. Unavailable values are `null`. An empty workflow directory produces an empty array. Identical inputs produce byte-identical JSON.

| Exit code | Meaning |
| --- | --- |
| `0` | Forecast completed, including skips and unknowns, or help/version displayed |
| `1` | Operational I/O failure such as permission denied or stdout write failure |
| `2` | Invalid arguments or inputs, including missing paths and malformed workflow or scenario files |

Errors go to stderr. Inputs are loaded and validated before any forecast is written.

## Develop

Run the same checks as CI. Start with [CONTRIBUTING.md](CONTRIBUTING.md) for the crate layout and testing approach.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo build --locked
cargo test --locked --all-targets --all-features
```
