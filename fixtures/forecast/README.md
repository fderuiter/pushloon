# Offline forecast examples

Each file under `scenarios/` describes one hypothetical event. The workflow examples live outside the live Actions directory.

- `event` identifies a branch push or pull request. Pull requests include an `action`.
- `branch` is the pushed branch. For pull requests use `base` for the target and `head` for the source. Branch names are short names.
- `files` lists repository-relative changed paths. Omission means unavailable. An empty list means the comparison found no changes.

[expected.json](expected.json) maps each scenario filename to the expected decision for every workflow filename. It is an independent test oracle. Production code must never read it. Test explanations separately so wording can evolve.

The `other-base` case deliberately points the source branch at `main` while targeting `stable`. The `push` case uses a docs-only change to show that path filters belong to a specific event.
