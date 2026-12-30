use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::{TempDir, tempdir};

const PUSH: &[&str] = &["--event", "push", "--before", "HEAD~1", "--after", "HEAD"];
const PR: &[&str] = &[
    "--event",
    "pull_request",
    "--base",
    "main",
    "--head",
    "HEAD",
    "--action",
    "opened",
];
const FILE: &str = ".github/workflows/test.yml";
const WORKFLOW: &str =
    "on:\n  push:\n    paths: ['src/**']\n  pull_request:\n    paths: ['src/**']\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim_end().into()
}
fn commit(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "test"]);
}
fn repo(workflow: &str) -> TempDir {
    let root = tempdir().unwrap();
    let dir = root.path();
    git(dir, &["init", "-q", "-b", "main"]);
    fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    fs::write(dir.join(FILE), workflow).unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    fs::write(dir.join("src/old"), "one").unwrap();
    fs::write(dir.join("delete"), "two").unwrap();
    commit(dir);
    root
}

fn cli(dir: &Path, args: &[&str]) -> Output {
    let outside = tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_pushloon"))
        .current_dir(outside.path())
        .args(["forecast", "--json", "--repo"])
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}
fn run(dir: &Path, args: &[&str]) -> Value {
    let out = cli(dir, args);
    assert!(out.status.success(), "{args:?}: {out:?}");
    assert!(out.stderr.is_empty());
    serde_json::from_slice(&out.stdout).unwrap()
}
fn decision(report: &Value) -> &str {
    report["workflows"][0]["decision"].as_str().unwrap()
}

#[test]
fn same_endpoints_base_only_change_triggers_push_but_skips_pr() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    let common = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["branch", "feature"]);
    fs::write(dir.join("src/old"), "base only").unwrap();
    commit(dir);
    git(dir, &["switch", "feature"]);
    fs::write(dir.join("guide"), "feature only").unwrap();
    commit(dir);
    let push = run(
        dir,
        &[
            "--event", "push", "--before", "main", "--after", "HEAD", "--branch", "main",
        ],
    );
    let pr = run(dir, PR);
    assert_eq!(decision(&push), "trigger");
    assert_eq!(decision(&pr), "skip");
    for key in ["base", "head"] {
        assert_eq!(pr["comparison"][key], push["comparison"][key]);
    }
    assert_eq!(pr["comparison"]["diff_start"], common);
    assert_eq!(pr["comparison"]["file_count"], 1);
    assert_eq!(push["comparison"]["file_count"], 2);
}

#[test]
fn changes_keep_both_move_names_deletions_and_unusual_names() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    for (file, pattern) in [
        ("b", "delete"),
        ("c", "**/新 file*"),
        ("d", "new"),
        ("e", "src/old"),
    ] {
        fs::write(
            dir.join(format!(".github/workflows/{file}.yaml")),
            format!("on: {{push: {{paths: ['{pattern}']}}}}"),
        )
        .unwrap();
    }
    commit(dir);
    let name = "src/新 file\tand\nline";
    fs::rename(dir.join("src/old"), dir.join(name)).unwrap();
    fs::remove_file(dir.join("delete")).unwrap();
    fs::write(dir.join("new"), "added").unwrap();
    commit(dir);
    let out = run(&dir.join("src"), PUSH);
    assert_eq!(out["comparison"]["file_count"], 4);
    assert_eq!(out["workflows"][1]["checks"][1]["matched_file"], name);
    assert_eq!(out["workflows"].as_array().unwrap().len(), 5);
    for row in out["workflows"].as_array().unwrap() {
        assert_eq!(row["decision"], "trigger");
    }
}

#[test]
fn attached_detached_and_sha_identity_and_tag_bypass() {
    let root = repo("on: {push: {branches: [main], tags: ['v*'], paths: ['src/**']}}");
    let dir = root.path();
    fs::write(dir.join("src/old"), "more").unwrap();
    commit(dir);
    assert_eq!(decision(&run(dir, PUSH)), "trigger");
    let sha = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["tag", "-a", "v1", "-m", "version"]);
    git(dir, &["switch", "--detach"]);
    assert_eq!(decision(&run(dir, PUSH)), "unknown");
    let explicit = run(
        dir,
        &[
            "--event", "push", "--before", "HEAD^", "--after", &sha, "--branch", "main",
        ],
    );
    assert_eq!(decision(&explicit), "trigger");
    let tag = run(
        dir,
        &["--event", "push", "--after", "refs/tags/v1", "--tag", "v1"],
    );
    assert_eq!(decision(&tag), "trigger");
    assert_eq!(tag["workflow_source"]["commit"], sha);
}

#[test]
fn new_branch_needs_boundary_and_empty_diff_is_known() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    git(dir, &["switch", "-c", "new"]);
    fs::write(dir.join("src/old"), "more").unwrap();
    commit(dir);
    fs::write(dir.join("guide"), "docs").unwrap();
    commit(dir);
    let mut args = vec!["--event", "push", "--after", "HEAD", "--new-branch"];
    let unknown = run(dir, &args);
    assert_eq!(decision(&unknown), "unknown");
    assert_eq!(unknown["comparison"]["state"], "incomplete");
    args.extend(["--first-pushed", "HEAD^"]);
    let new = run(dir, &args);
    assert_eq!(decision(&new), "trigger");
    assert_eq!(new["comparison"]["push_commits"], 2);
    let empty = run(
        dir,
        &["--event", "push", "--after", "HEAD", "--before", "HEAD"],
    );
    assert_eq!(decision(&empty), "skip");
    assert_eq!(empty["comparison"]["state"], "empty");
    let unavailable = run(dir, &["--event", "push", "--after", "HEAD"]);
    assert_eq!(unavailable["comparison"]["state"], "unavailable");
    assert_eq!(decision(&unavailable), "unknown");
}

#[test]
fn missing_ambiguous_and_conflicting_inputs_fail_without_json() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    git(dir, &["tag", "main"]);
    for args in [
        PR,
        &["--event", "push", "--after", "missing"],
        &["--event", "push", "--after", "HEAD", "--base", "main"],
        &["--scenario", "f"],
        &[
            "--event", "push", "--after", "HEAD", "--tag", "t", "--branch", "main",
        ],
        &[
            "--event",
            "push",
            "--after",
            "HEAD",
            "--new-branch",
            "--before",
            "main",
        ],
    ] {
        let output = cli(dir, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
    assert_eq!(
        decision(&run(
            dir,
            &[
                "--event",
                "pull_request",
                "--base",
                "refs/heads/main",
                "--head",
                "HEAD",
                "--action",
                "opened"
            ]
        )),
        "skip"
    );
}

#[test]
fn shallow_history_and_unrelated_commits_are_incomplete() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    fs::write(dir.join("guide"), "docs").unwrap();
    commit(dir);
    let shallow = tempdir().unwrap();
    git(
        shallow.path(),
        &[
            "clone",
            "--no-local",
            "--depth=2",
            dir.to_str().unwrap(),
            ".",
        ],
    );
    assert_eq!(decision(&run(shallow.path(), PR)), "unknown");
    assert_eq!(decision(&run(shallow.path(), PUSH)), "unknown");
    let other = git(dir, &["commit-tree", "HEAD^{tree}", "-m", "other"]);
    git(dir, &["switch", "--detach", &other]);
    assert_eq!(decision(&run(dir, PR)), "unknown");
    assert_eq!(
        decision(&run(
            dir,
            &["--event", "push", "--before", "main", "--after", "HEAD"]
        )),
        "skip"
    );
}

#[test]
fn criss_cross_never_picks_an_arbitrary_base() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    let make = |msg: &str, parents: &[&str]| {
        let mut args = vec!["commit-tree", "HEAD^{tree}", "-m", msg];
        for p in parents {
            args.extend(["-p", p]);
        }
        git(dir, &args)
    };
    let a = make("a", &["HEAD"]);
    let b = make("b", &["HEAD"]);
    let left = make("left", &[&a, &b]);
    let right = make("right", &[&b, &a]);
    let out = run(
        dir,
        &[
            "--event",
            "pull_request",
            "--base",
            &left,
            "--head",
            &right,
            "--action",
            "opened",
        ],
    );
    assert_eq!(decision(&out), "unknown");
    assert_eq!(out["comparison"]["notes"][0], "multiple merge bases");
}

#[test]
fn read_only_with_dirty_index_untrusted_configuration_and_deterministic_json() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    fs::write(dir.join(".gitattributes"), "* diff=test filter=test").unwrap();
    fs::write(dir.join("src/old"), "changed").unwrap();
    commit(dir);
    fs::write(dir.join(FILE), "on: pull_request").unwrap();
    git(dir, &["add", FILE]);
    fs::write(dir.join("src/old"), "dirty").unwrap();
    for key in [
        "diff.external",
        "diff.test.command",
        "diff.test.textconv",
        "filter.test.clean",
        "filter.test.smudge",
        "core.fsmonitor",
    ] {
        git(dir, &["config", key, "touch SENTINEL"]);
    }
    let snapshot = || {
        let mut data = vec![];
        for path in [".git/index", ".git/HEAD", ".git/config", FILE, "src/old"] {
            data.push(fs::read(dir.join(path)).unwrap());
        }
        data.push(git(dir, &["-c", "core.fsmonitor=false", "show-ref"]).into_bytes());
        data
    };
    let before = snapshot();
    let first = cli(dir, PUSH);
    let second = cli(dir, PUSH);
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(
        decision(&serde_json::from_slice(&first.stdout).unwrap()),
        "trigger"
    );
    let mut args = PUSH.to_vec();
    let directory = dir.join(".github/workflows");
    args.extend(["--workflows", directory.to_str().unwrap()]);
    assert_eq!(decision(&run(dir, &args)), "skip");
    assert_eq!(snapshot(), before);
    assert!(!dir.join("SENTINEL").exists());
}

#[cfg(unix)]
#[test]
fn invalid_utf8_is_never_replaced() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let root = repo(WORKFLOW);
    let dir = root.path();
    // Bypass worktree encoding restrictions (including APFS).
    let blob = git(dir, &["rev-parse", "HEAD:delete"]);
    let updated = Command::new("git")
        .current_dir(dir)
        .args(["update-index", "--add", "--cacheinfo", "100644", &blob])
        .arg(OsStr::from_bytes(b"src/\xff"))
        .output()
        .unwrap();
    assert!(updated.status.success(), "{updated:?}");
    git(dir, &["commit", "-qm", "raw path"]);
    let out = cli(dir, PUSH);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains("UTF-8"));
}

#[test]
fn discovery_and_platform_overrides_work_through_cli() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    fs::write(dir.join("guide"), "docs").unwrap();
    commit(dir);
    for (extra, expected) in [
        (&["--push-commits", "1000"][..], "skip"),
        (&["--push-commits", "1001"][..], "trigger"),
        (&["--diff-timeout"][..], "trigger"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_pushloon"))
            .current_dir(dir.join("src"))
            .args(["forecast", "--json"])
            .args(PUSH)
            .args(extra)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(decision(&report), expected);
    }
}

#[test]
fn missing_promisor_object_never_starts_a_remote_helper() {
    let root = repo(WORKFLOW);
    let dir = root.path();
    git(dir, &["config", "remote.origin.promisor", "true"]);
    git(dir, &["config", "remote.origin.url", "ext::touch SENTINEL"]);
    git(dir, &["config", "protocol.ext.allow", "always"]);
    let sha = git(dir, &["rev-parse", "HEAD"]);
    let missing = "a".repeat(sha.len());
    let out = cli(dir, &["--event", "push", "--after", &missing]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(!dir.join("SENTINEL").exists());
    assert!(!String::from_utf8(out.stderr).unwrap().contains("ext::"));
}
