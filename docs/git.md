# Local Git comparisons

PushLoon needs a stable local repository and a trusted Git executable on PATH. No remote is required. Use `--repo /path/to/project` from anywhere. A subdirectory works too. Git mode reads the proposed commit's workflow blobs. For PRs this approximates GitHub's merge-ref configuration with the source snapshot. Base-only workflow changes or merge conflicts can make that snapshot differ from GitHub. Use an explicit `--workflows` directory to model a prepared snapshot.

## Choosing the comparison

| Event | File evidence |
| --- | --- |
| Existing branch | Compare trees at `--before` and `--after` directly, even across a force update. Omit before when unavailable. |
| Pull request | Resolve `--base` and `--head`, then compare their unique best common ancestor with head. Multiple best ancestors, missing history or unrelated histories leave paths uncertain. |
| New branch | Supply `--new-branch --first-pushed REV --after HEAD`. For a known single line of new commits, compare the parent of the oldest newly pushed commit with after. The caller establishes the boundary. A root, merge, non-ancestor or missing boundary yields incomplete evidence. |
| Tag | `--tag NAME --after REV` uses the named tag and REV's workflows. No path comparison is needed. |

The [GitHub comparison rules](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#git-diff-comparisons) distinguish endpoint and three-dot comparisons. See [git diff](https://git-scm.com/docs/git-diff), [git merge-base](https://git-scm.com/docs/git-merge-base) and [the reproducible example](../examples/compare.sh). The demo simulates a non-fast-forward update to main. It never pushes anything.

Use local branches, annotated or lightweight tags pointing to commits, commit IDs, `HEAD` or ancestry like `HEAD~2`. [Revision syntax](https://git-scm.com/docs/gitrevisions) is restricted to one commit. Ranges, object paths and reflog expressions are excluded. An invalid or ambiguous explicit revision is an input error. Try `refs/heads/main` or `refs/tags/main` to disambiguate. [git rev-parse](https://git-scm.com/docs/git-rev-parse) verifies the commit and separately identifies local branch refs. A tag or SHA used as a revision supplies no branch name. A push defaults to a branch event unless `--tag` is given.

[git diff-tree](https://git-scm.com/docs/git-diff-tree) supplies NUL-delimited names, preserving tabs, spaces, Unicode and newlines. Non-UTF-8 paths cause a diagnostic. Moves contribute both deleted and added names, independent of similarity settings. The count is of changed paths. GitHub may pair renames differently or count them once. Path decisions involving old names and predictions near the file limit can differ. Submodule changes refer to the gitlink path.

## Evidence

JSON `workflow_source.kind` is `directory` for explicit inputs and `revision` with a full `commit` otherwise. The `comparison` object records the following.

- `strategy` is `supplied`, `endpoints`, `merge_base`, `new_branch_parent` or `tag`.
- `base` is the PR target, previous push commit or first pushed commit. `head` is the proposed revision. `diff_start` is the actual left endpoint. Missing IDs are null.
- `file_count` is zero for a known empty comparison and null if unavailable. `state` distinguishes `available`, `empty`, `unavailable`, `incomplete`, `limited`, `bypassed` and `not_applicable`. Check `notes` for limitations and each workflow's checks for the effect.
- `push_commits` is supplied with `--push-commits` or estimated using [rev-list](https://git-scm.com/docs/git-rev-list) on `diff_start..head`. `count_source` distinguishes `supplied` from `reachable_difference`. Reachability can differ from the actual event count, especially with rewrites or commits already on other refs. Prefer event evidence when known. `diff_timeout` records the explicit `--diff-timeout` assumption.
- Shallow repositories can provide endpoint trees but hide ancestry. PushLoon declines PR and new-branch ancestry predictions there. An uncertain push count leaves a negative path result unknown unless a supplied count establishes whether fallback applies. Positive matches remain valid under either outcome.

## ADR 1 · Git adapter

We compared three approaches on revision support, offline control, read-only tree access and packaging. [git2](https://docs.rs/git2/latest/git2/struct.Repository.html) provides tree diffs and revision parsing through native libgit2. [gix](https://docs.rs/gix/latest/gix/struct.Repository.html) provides Rust-native object access and revision parsing with additional feature and dependency choices. Both can avoid subprocess startup and would require testing their revision, configuration and diff behavior separately. Direct Git gives developers their installed revision semantics, explicit [no-lazy-fetch and no-replace-objects controls](https://git-scm.com/docs/git), and zero Git library dependencies. We accept process startup and a recent Unix Git requirement. Scenario mode stays independent.

Only fixed plumbing commands run. The adapter clears inherited Git settings, disables global/system config, protocols, prompts, pagers, optional locks, hooks, fsmonitor, external diffs and text conversion. No shell, checkout, index refresh or automatic fetch is requested. Git still parses local repository metadata. Use maintained Git and a trusted PATH. This is not an OS sandbox. Diagnostics omit raw Git output.

Local guards include a 30-second output wait per command, 64 KiB metadata responses, 16 MiB tree/diff output, and at most 512 workflows or 16 MiB of workflow text per Git snapshot. A local failure never establishes a GitHub timeout.
