# Trigger compatibility

Use [GitHub workflow syntax](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax) and the [pull_request event definition](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#pull_request) as the reference. The evaluator tests only the subscription for the supplied event. A missing subscription skips. Unsupported declared events and unmodeled options produce unknown unless another applicable check definitively fails.

| Rule | Behavior |
| --- | --- |
| `pull_request.types` | Defaults to `opened`, `synchronize` and `reopened`. An explicit list replaces the defaults. Activity identifiers are compared literally. Missing activity is unknown. |
| `branches` / `branches-ignore` | Pushed branch or PR target, case-sensitive short name. |
| `tags` / `tags-ignore` | Pushed tag only. Configuring only one ref category excludes the other, including ignore-only subscriptions. Neither category configured permits both. |
| `paths` | At least one changed file must remain included after applying all patterns to that file. |
| `paths-ignore` | At least one file must avoid every ignore rule. Empty comparisons fail either path filter. |
| Combined rules | Applicable activity, ref and path checks must all pass. Tag pushes bypass paths. |
| Unsupported | Expressions, ambiguous triple stars, repeated leading negation and unrecognized escapes can yield unknown. Jobs, steps, repository policy, PR mergeability, delivery limits for multi-ref pushes and actual event delivery are outside the model. |

## ADR 2 · Pattern matching

The [filter cheat sheet](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#filter-pattern-cheat-sheet) differs from filesystem globbing, particularly for postfix repetition and paths starting at repository root. Translate the supported grammar to anchored, escaped expressions in a [Rust RegexSet](https://docs.rs/regex/latest/regex/struct.RegexSet.html). This gives a bounded compiled size (2 MiB per filter), avoids backtracking and returns matching rule indices. Select the last match for each candidate independently. A sorted path witness makes results reproducible. For ignore lists a successful witness has no matching pattern.

| Syntax | Meaning |
| --- | --- |
| `*` | Zero or more non-slash characters. `*.js` matches root files. |
| `**` | May cross slashes. A whole `**/` component can consume zero directories. `src/**/a` includes `src/a`. |
| `?` / `+` | Optional or one-or-more copies of the preceding character or class. `*.jsx?` covers both extensions. |
| `[CB]` / `[0-9a-z]` | ASCII alphanumerics and ascending ranges within digits, uppercase or lowercase. |
| Leading `!` | Exclude after inclusion. A later positive match includes again, as in `['**', '!docs/**', 'docs/public/**']`. |
| Backslash | Escape `* ? + [ ] !` or backslash itself. Use YAML single quotes, for example `'file\?.rs'`. |

Include and ignore keys for the same category conflict. Use a positive pattern in every inclusion list. Negation inside an ignore list, dangling escapes, malformed classes and misplaced quantifiers are input errors. Lists must be nonempty sequences of nonempty strings. Single-document UTF-8 inputs are capped at 1 MiB each. YAML duplicate and merge keys, unsupported tags and excessive nesting or expansion are rejected. Validation covers modeled trigger syntax, not the full Actions schema or a closed catalog of event identifiers.

## Platform behavior

The [GitHub diff limits](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#git-diff-comparisons) are centralized in [platform.rs](../src/platform.rs). Above 1,000 pushed commits, or for a known GitHub diff timeout, path checks pass regardless of files. Other filters still apply. Use `--push-commits N` for a branch push or `--diff-timeout` to model that evidence in either input mode. Explicit scenarios otherwise assume normal diff generation.

GitHub evaluates up to 3,000 files. Above that boundary PushLoon conservatively marks path checks unknown. Local ordering cannot establish the server window. A known fallback takes precedence. A workflow without path filters does not need a diff. [Git comparison limitations](git.md) describe shallow history and rename counting.
