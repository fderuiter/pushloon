#!/bin/sh
# Run from the PushLoon checkout after cargo build --locked --release.
set -eu
binary=${PUSHLOON:-"$PWD/target/release/pushloon"}
repo=$(mktemp -d)
trap 'rm -rf "$repo"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git init -q -b main "$repo"
cd "$repo"
commit() {
    git add .
    git -c user.name=Demo -c user.email=demo@example.org commit -qm "$1"
}
mkdir -p .github/workflows src
cat > .github/workflows/build.yml <<'YAML'
on:
  push:
    paths: ['src/**']
  pull_request:
    paths: ['src/**']
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - run: echo build
YAML
echo original > src/app
commit common
git branch feature
echo changed > src/app
commit base-only
git switch -q feature
echo docs > guide.md
commit feature-only
"$binary" forecast --event push --before main --after HEAD --branch main
"$binary" forecast --event pull_request --base main --head HEAD --action opened
