# PushLoon

**Know before you push.** Preview which GitHub Actions workflows a change would trigger and see the rule behind each decision.

PushLoon is in development. This repository contains the [roadmap](ROADMAP.md) and [first acceptance cases](fixtures/forecast). The CLI is planned and has no published package yet.

## One file changes the forecast

Imagine a workflow that runs on pull requests targeting `main` when at least one changed file is under `src/`. Your branch is named `feature/checkout`.

| Files in the pull request | Forecast | Why |
| --- | --- | --- |
| `docs/setup.md` | Skip | No path matches `src/**` |
| `docs/setup.md` and `src/cart.rs` | Trigger | The base is `main` and `src/cart.rs` matches |
| File list unavailable | Unknown | The path filter needs evidence |

If the workflow supplies a required check, the first case can leave a PR waiting for a check that never reports. A job skipped by a condition has different consequences. See [GitHub’s required check guidance](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks).

## Planned command

```sh
pushloon forecast --workflows .github/workflows --scenario pr.json
```

The first version will read local workflow files and an explicit event description. It will explain trigger eligibility without executing workflows, contacting GitHub or predicting test results. Repository rules and live runner state are outside this first forecast.

Start with the [scenario format](fixtures/forecast/README.md) or [first milestone](ROADMAP.md).
