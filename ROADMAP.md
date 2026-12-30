# PushLoon roadmap

Each milestone ends with a demonstration another developer can reproduce.

## M1 · Forecast one event offline

The first milestone provides a small Rust CLI with one command. See the [implemented compatibility and limits](README.md#compatibility).

```sh
cargo run -- forecast --workflows fixtures/forecast/workflows --scenario fixtures/forecast/scenarios/docs.json
```

- Discover immediate `.yml` and `.yaml` files in the supplied directory in stable order. An empty directory is a valid result. Report a missing directory as an input error.
- Read scalar, sequence and mapping forms of `on`. Preserve the YAML key `on` as text. Handle branch pushes and the default pull request activities (opened, synchronize, reopened).
- Match literal branches and positive path patterns consisting of literal files or literal directories ending in `/**`. For a pull request evaluate the base branch. Combine branch and path filters with AND. One matching file satisfies a positive path list.
- Return `trigger`, `skip` or `unknown` for each workflow with the deciding rule and evidence. A definitive mismatch can settle a decision even when a different input is missing. Never silently approximate an unsupported filter.
- Provide readable output and versioned `--json` output. Reserve nonzero exit codes for invalid inputs or operational errors. A forecast containing skips or unknowns is still a successful analysis.
- Keep the evaluator independent of the CLI. Treat workflow files as data. No network, credentials, shell evaluation or execution of actions.

**Done when** every [acceptance case](fixtures/forecast/expected.json) passes through the public CLI, repeated JSON output is byte-identical, and malformed input yields a useful diagnostic. Include tests for both workflow extensions, trigger shorthand, empty directories, missing facts and unsupported syntax. Document actual commands and limitations.

## M2 · Forecast a real change (implemented)

Read a local Git comparison with explicit refs. Distinguish pull request three-dot comparisons from ordinary existing-branch push two-dot comparisons. Document missing history, new branches, tag pushes and GitHub’s file and commit limits. Add ordered exclusions, re-inclusions, ignore lists and activity types.

**Done when** a temporary Git repository demonstrates different forecasts for the same commits under push and pull request events. Explain any divergence from GitHub’s available diff.

[Run the demonstration](examples/compare.sh) after a release build. A base-only source change triggers the push forecast and skips the docs-only PR. See [comparison evidence](docs/git.md) and [trigger coverage](docs/compatibility.md) for supported cases and uncertainty.

## M3 · Explain jobs and compare revisions

Evaluate supported job conditions, dependencies and static matrices. Keep runtime outputs unknown. Compare two workflow revisions against the same event and changed files, then show which decisions changed and why.

**Done when** a one-line matrix edit shows the added job combinations and a dynamic matrix produces no invented job count.

## M4 · Identify missing checks

Accept a saved rules snapshot before adding optional read-only GitHub access. Model required check identity, ambiguous producers, branch filters and merge queues. Distinguish a skipped workflow from a skipped job.

**Done when** the docs-only example warns about a missing required check only with supporting rule evidence. A repository without configured checks produces no false blocker.

## M5 · Replay history

Evaluate recorded events against original and proposed workflow snapshots. Separate observed outcomes, predictions and unresolved inputs. Include a reproducible disagreement report.

**Done when** an offline replay identifies affected pull requests and accounts for every inconclusive case. Consider runner-minute estimates and a shareable HTML report once replay accuracy is measured.

## Reference behavior

Use GitHub’s [workflow syntax](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax) and [event definitions](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows) as the baseline. Add a regression fixture for each corrected discrepancy. Keep unsupported cases visible in the documentation.
