# PushLoon

**Know before you push.** Find out which GitHub Actions workflows your commits would trigger, skip, or leave uncertain. Run this on a feature branch with a local `main`.

```sh
pushloon forecast --repo . --event pull_request --base main --head HEAD --action synchronize
```

PushLoon reads the workflows committed at `HEAD` and compares your changes since the common ancestor. A docs-only PR can skip the build even if `main` changed application code after you branched.

```text
Forecast for pull_request
Workflows at df614d8be6f3
PR merge base · available · f3bf41c58d90 → df614d8be6f3 · 1 changed path
SKIP     "build.yml"
         The changed file does not match ["src/**"].

0 trigger · 1 skip · 0 unknown
```

Compare the same two commits as a proposed update to `main` and the build **triggers**. The direct comparison includes the change to `src/app` on `main`. [Reproduce both forecasts](examples/compare.sh) in a disposable repository with `cargo build --locked --release && ./examples/compare.sh`.

## Get started

Install [rustup](https://rustup.rs/) and a system linker. This repo pins Rust 1.101.0. Git forecasts require a recent Git with `--no-lazy-fetch` support on a Unix-like system. The first build can download the toolchain and dependencies.

```sh
git clone https://github.com/fderuiter/pushloon.git
cd pushloon
cargo install --locked --path .
pushloon forecast --help
```

## Forecast your change

```sh
# Push one commit to main
pushloon forecast --event push --before HEAD~1 --after HEAD --branch main

# PR against a local target branch, with machine-readable evidence
pushloon forecast --repo . --event pull_request --base main --head HEAD --action opened --json

# New branch with two newly pushed commits on a linear history
pushloon forecast --event push --new-branch --first-pushed HEAD~1 --after HEAD --branch topic

# Proposed tag pointing to HEAD
pushloon forecast --event push --after HEAD --tag v1.2.0 --detailed
```

Git discovery starts in the current directory or `--repo`. PushLoon runs offline and leaves the worktree, index and refs alone. Supply `--branch` when the event name differs from the local branch, or when using SHAs, remote-tracking refs or detached HEAD. For a PR this means the target branch.

By default, workflow files come from `.github/workflows` at `--head` or `--after`. Pass `--workflows .github/workflows` to try uncommitted workflow edits. That directory is relative to the caller. The change list still comes from commits. [Git comparisons and limitations](docs/git.md)

### Explicit scenarios

No Git installation is necessary for supplied files. Try the [checked-in examples](fixtures/forecast).

```sh
pushloon forecast --workflows fixtures/forecast/workflows --scenario fixtures/forecast/scenarios/docs.json
```

For your own JSON scenario, use short ref names and repository-relative paths.

```json
{"event":"pull_request","action":"opened","base":"main","head":"feature/cart","files":["src/cart.rs"]}
```

For `push` use `branch` or `tag`. Omit a fact or use `null` when unavailable. An empty `files` array means a known empty comparison.

## Compatibility

| Area | Supported |
| --- | --- |
| Events | Branch and tag pushes, pull requests with default or explicit activities |
| Filters | Branches, tags, paths, ignore lists, ordered exclusions and re-inclusions, wildcards and escapes |
| Workflows | Immediate regular UTF-8 `.yml` and `.yaml` files, scalar, sequence or mapping `on` |
| Comparison | Supplied files, endpoint and merge-base diffs, evidence for platform limits |

A known mismatch means `skip`. Matching all applicable rules means `trigger`. Otherwise the result is `unknown`. Missing history, unsupported rules or a large diff can leave a prediction uncertain. These forecasts cover trigger eligibility. Job conditions, server settings, approvals, commit-message skips and mergeability can affect actual runs. [Trigger compatibility](docs/compatibility.md) · [Roadmap](ROADMAP.md)

## JSON and exit codes

`--json` writes one newline-terminated object with `schema_version: 1`, `event` and filename-ordered `workflows`. Each entry has `file`, `decision` and ordered `checks` with `rule`, `status` (`match`, `mismatch` or `unknown`), `reason` and evidence. Unavailable values are `null`. Identical inputs produce byte-identical JSON. M2 adds `workflow_source`, [`comparison`](docs/git.md#evidence) and new rule and reason values. Consumers should tolerate additional fields and codes. Use `--detailed` for all checks in plain text.

| Exit | Meaning |
| --- | --- |
| 0 | Forecast completed, including skips, unknowns and empty directories, or help/version displayed |
| 1 | Operational failure such as permission denied or stdout write failure |
| 2 | Invalid arguments or inputs, including missing or ambiguous revisions |

Diagnostics go to stderr. Inputs are validated before writing a forecast.

## Develop

See [CONTRIBUTING.md](CONTRIBUTING.md) for module boundaries, decisions and tests.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo build --locked
cargo test --locked --all-targets --all-features
cargo test --locked --doc
cargo build --locked --release
```
