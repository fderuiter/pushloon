use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::Value;
use tempfile::{TempDir, tempdir};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pushloon"))
}

fn forecast(workflows: &Path, scenario: &Path) -> Command {
    let mut command = cli();
    command
        .args(["forecast", "--workflows"])
        .arg(workflows)
        .arg("--scenario")
        .arg(scenario);
    command
}

fn run(command: &mut Command) -> Output {
    command.output().unwrap()
}

fn successful(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
}

fn json(output: &Output) -> Value {
    successful(output);
    assert_eq!(output.stdout.last(), Some(&b'\n'));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    report
}

fn assert_error(output: &Output, code: i32, fragments: &[&str]) {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    for fragment in fragments {
        assert!(
            diagnostic.contains(fragment),
            "{diagnostic:?} lacks {fragment:?}"
        );
    }
}

struct LocalInputs {
    root: TempDir,
    workflows: PathBuf,
    scenario: PathBuf,
}

impl LocalInputs {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let workflows = root.path().join("workflows");
        let scenario = root.path().join("event.json");
        fs::create_dir(&workflows).unwrap();
        fs::write(&scenario, r#"{"event":"push"}"#).unwrap();
        Self {
            root,
            workflows,
            scenario,
        }
    }

    fn forecast(&self) -> Command {
        forecast(&self.workflows, &self.scenario)
    }
}

#[test]
fn acceptance_fixtures_through_the_real_cli() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/forecast");
    let scenarios = fixture.join("scenarios");
    let workflows = fixture.join("workflows");
    let expected: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_slice(&fs::read(fixture.join("expected.json")).unwrap()).unwrap();

    let mut names: Vec<_> = fs::read_dir(&scenarios)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, expected.keys().cloned().collect::<Vec<_>>());
    assert!(!names.is_empty());

    // Absolute inputs work outside the repository and do not depend on Git.
    let cwd = tempdir().unwrap();
    for (name, expected) in expected {
        let scenario = scenarios.join(&name);
        let mut command = forecast(&workflows, &scenario);
        command.arg("--json").current_dir(cwd.path());
        let output = run(&mut command);
        let report = json(&output);
        let rows = report["workflows"].as_array().unwrap();
        let observed: Vec<_> = rows
            .iter()
            .map(|row| {
                (
                    row["file"].as_str().unwrap(),
                    row["decision"].as_str().unwrap(),
                )
            })
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(file, result)| (file.as_str(), result.as_str()))
            .collect();
        assert_eq!(observed, expected, "{name}");
        assert_eq!(output.stdout, run(&mut command).stdout, "{name}");
    }
}

#[test]
fn immediate_discovery_is_sorted_and_preserves_unicode_and_spaces() {
    let input = LocalInputs::new();
    let scenario = input.root.path().join("pré view.json");
    fs::write(
        &scenario,
        r#"{"event":"push","files":["guide/naïve setup.md"]}"#,
    )
    .unwrap();
    fs::create_dir(input.workflows.join("subdir.yaml")).unwrap();
    fs::write(input.workflows.join("subdir.yaml/broken.yml"), "on: [").unwrap();
    fs::write(input.workflows.join("ignored.yml.txt"), "on: [").unwrap();
    fs::write(input.workflows.join("ignored.YAML"), "on: [").unwrap();
    fs::write(input.workflows.join("z.yml"), "on: push").unwrap();
    fs::write(input.workflows.join("a plan.yaml"), "on: [push]").unwrap();
    fs::write(
        input.workflows.join("中.yaml"),
        "on: {push: {paths: ['guide/naïve setup.md']}}",
    )
    .unwrap();

    let report = json(&run(forecast(
        Path::new("workflows"),
        Path::new(scenario.file_name().unwrap()),
    )
    .arg("--json")
    .current_dir(input.root.path())));
    let rows = report["workflows"].as_array().unwrap();
    let names: Vec<_> = rows
        .iter()
        .map(|row| row["file"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["a plan.yaml", "z.yml", "中.yaml"]);
    assert_eq!(rows[2]["decision"], "trigger");
    assert_eq!(rows[2]["checks"][1]["matched_file"], "guide/naïve setup.md");
    assert_eq!(
        rows[2]["checks"][1]["matched_pattern"],
        "guide/naïve setup.md"
    );
}

#[test]
fn empty_and_missing_directories_have_different_outcomes() {
    let input = LocalInputs::new();
    let report = json(&run(input.forecast().arg("--json")));
    assert!(report["workflows"].as_array().unwrap().is_empty());
    let output = run(&mut input.forecast());
    successful(&output);
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("No workflow files found.")
    );

    let missing = input.root.path().join("missing");
    let output = run(forecast(&missing, &input.scenario).arg("--json"));
    assert_error(&output, 2, &["cannot read workflow directory", "missing"]);
    let output = run(forecast(&input.scenario, &input.scenario).arg("--json"));
    assert_error(
        &output,
        2,
        &["cannot read workflow directory", "event.json"],
    );
}

#[test]
fn reports_malformed_workflows_without_partial_json() {
    let input = LocalInputs::new();
    fs::write(input.workflows.join("a-good.yml"), "on: push").unwrap();
    fs::write(input.workflows.join("b-broken.yaml"), "on: [push,\n").unwrap();
    let output = run(input.forecast().arg("--json"));
    assert_error(&output, 2, &["malformed workflow", "b-broken.yaml", "line"]);

    fs::write(
        input.workflows.join("b-broken.yaml"),
        "on: {push: {paths: src}}",
    )
    .unwrap();
    let output = run(input.forecast().arg("--json"));
    assert_error(
        &output,
        2,
        &["malformed workflow", "b-broken.yaml", "on.push.paths"],
    );
}

#[test]
fn reports_malformed_and_missing_scenarios_on_stderr() {
    let input = LocalInputs::new();
    fs::write(&input.scenario, "{\"event\":}").unwrap();
    let output = run(input.forecast().arg("--json"));
    assert_error(&output, 2, &["malformed scenario", "event.json", "line 1"]);

    fs::remove_file(&input.scenario).unwrap();
    let output = run(input.forecast().arg("--json"));
    assert_error(&output, 2, &["scenario", "event.json"]);
}

#[cfg(unix)]
#[test]
fn diagnoses_unreadable_files_and_rejects_symlinks() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let input = LocalInputs::new();
    let workflow = input.workflows.join("private.yml");
    fs::write(&workflow, "on: push").unwrap();
    fs::set_permissions(&workflow, fs::Permissions::from_mode(0o000)).unwrap();
    // Privileged test users can read a mode-000 file.
    if fs::File::open(&workflow).is_err() {
        let output = run(input.forecast().arg("--json"));
        assert_error(
            &output,
            1,
            &["workflow", "private.yml", "Permission denied"],
        );
    }
    fs::remove_file(&workflow).unwrap();
    symlink(&input.scenario, &workflow).unwrap();
    let output = run(input.forecast().arg("--json"));
    assert_error(&output, 2, &["workflow", "private.yml", "regular file"]);
}

#[test]
fn rejects_oversize_and_invalid_utf8_without_decoding_workflow_text() {
    let input = LocalInputs::new();
    let path = input.workflows.join("broken.yml");
    fs::File::create(&path)
        .unwrap()
        .set_len(1024 * 1024 + 1)
        .unwrap();
    assert_error(
        &run(input.forecast().arg("--json")),
        2,
        &["broken.yml", "exceeds 1 MiB"],
    );

    fs::write(&path, [0xff]).unwrap();
    assert_error(
        &run(input.forecast().arg("--json")),
        2,
        &["broken.yml", "UTF-8"],
    );
}

#[test]
fn terminal_reports_plain_decisions_and_never_runs_jobs() {
    let input = LocalInputs::new();
    fs::write(
        input.workflows.join("plain.yml"),
        "on: push\njobs:\n  write:\n    runs-on: ubuntu-latest\n    steps:\n      - run: touch sentinel\n",
    ).unwrap();
    fs::write(
        input.workflows.join("unknown.yaml"),
        "on: {push: {paths: ['src/**']}}",
    )
    .unwrap();
    fs::write(input.workflows.join("skip.yml"), "on: pull_request").unwrap();
    let output = run(input
        .forecast()
        .current_dir(input.root.path())
        .env("NO_COLOR", "1"));
    successful(&output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains('\x1b'));
    for label in [
        "TRIGGER",
        "SKIP",
        "UNKNOWN",
        "Changed file list is unavailable",
    ] {
        assert!(stdout.contains(label), "{stdout}");
    }
    assert!(!input.root.path().join("sentinel").exists());
}

#[test]
fn help_version_and_usage_errors_follow_cli_exit_codes() {
    for args in [vec!["--help"], vec!["forecast", "--help"]] {
        let output = run(cli().args(args));
        successful(&output);
        assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
    }
    let version = run(cli().arg("--version"));
    successful(&version);
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim_end(),
        concat!("pushloon ", env!("CARGO_PKG_VERSION"))
    );
    assert_error(
        &run(cli().arg("forecast")),
        2,
        &["--workflows", "--scenario"],
    );
}
