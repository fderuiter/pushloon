use proptest::prelude::*;
use pushloon::{
    BranchSource, Decision, Event, Evidence, Reason, Scenario, Status, evaluate, parse_scenario,
    parse_workflow,
};

fn decision(yaml: &str, json: &str) -> Decision {
    evaluate(
        &parse_workflow(yaml).unwrap(),
        &parse_scenario(json).unwrap(),
    )
    .decision
}

#[test]
fn events_and_activities_use_the_declared_subscription() {
    let workflow = "on: [push, pull_request, workflow_dispatch]";
    for (scenario, expected) in [
        (r#"{"event":"push"}"#, Decision::Trigger),
        (
            r#"{"event":"pull_request","action":"opened"}"#,
            Decision::Trigger,
        ),
        (
            r#"{"event":"pull_request","action":"synchronize"}"#,
            Decision::Trigger,
        ),
        (
            r#"{"event":"pull_request","action":"reopened"}"#,
            Decision::Trigger,
        ),
        (
            r#"{"event":"pull_request","action":"closed"}"#,
            Decision::Skip,
        ),
        (r#"{"event":"pull_request"}"#, Decision::Unknown),
        (r#"{"event":"workflow_dispatch"}"#, Decision::Unknown),
        (r#"{"event":"issues","action":"opened"}"#, Decision::Skip),
    ] {
        assert_eq!(decision(workflow, scenario), expected, "{scenario}");
    }
    assert_eq!(
        decision("on: {push: {tags: ['v*']}}", r#"{"event":"push"}"#),
        Decision::Skip
    );
    assert_eq!(
        decision(
            "on: {push: {tags-ignore: ['v*'], branches: [main]}}",
            r#"{"event":"push","branch":"main"}"#
        ),
        Decision::Trigger
    );
}

#[test]
fn pull_request_branch_evidence_names_the_base_and_uses_its_value() {
    let workflow = parse_workflow("on: {pull_request: {branches: [main]}}").unwrap();
    let scenario = parse_scenario(
        r#"{"event":"pull_request","action":"synchronize","base":"stable","head":"main"}"#,
    )
    .unwrap();
    let forecast = evaluate(&workflow, &scenario);
    assert_eq!(forecast.decision, Decision::Skip);
    assert!(forecast.checks.iter().any(|check| matches!(&check.evidence,
        Evidence::Branch { source: BranchSource::PullRequestBase, branch: Some("stable"), patterns }
        if patterns == &["main"] && check.reason == Reason::BranchNotMatched && check.status == Status::Mismatch
    )));
}

#[test]
fn uses_both_filters_and_preserves_uncertainty_until_a_mismatch() {
    let workflow = "on: {pull_request: {branches: [main], paths: ['src/**', 'Cargo.toml']}}";
    for (facts, expected) in [
        (r#""base":"main","files":["Cargo.toml"]"#, Decision::Trigger),
        (
            r#""base":"main","files":["docs/setup.md","src/nested/app.rs"]"#,
            Decision::Trigger,
        ),
        (r#""base":"stable","files":["src/lib.rs"]"#, Decision::Skip),
        (
            r#""base":"main","files":["src","src-extra/lib.rs","nested/src/lib.rs","SRC/lib.rs"]"#,
            Decision::Skip,
        ),
        (r#""base":"main""#, Decision::Unknown),
        (r#""files":["src/lib.rs"]"#, Decision::Unknown),
        (r#""base":"stable""#, Decision::Skip),
        (r#""files":["docs/setup.md"]"#, Decision::Skip),
        (r#""files":[]"#, Decision::Skip),
    ] {
        let scenario = format!(r#"{{"event":"pull_request","action":"opened",{facts}}}"#);
        assert_eq!(decision(workflow, &scenario), expected, "{scenario}");
    }

    assert_eq!(
        decision(
            workflow,
            r#"{"event":"pull_request","base":"stable","files":["src/lib.rs"]}"#
        ),
        Decision::Skip
    );
    assert_eq!(
        decision(workflow, r#"{"event":"pull_request","action":"closed"}"#),
        Decision::Skip
    );
}

#[test]
fn expanded_filters_and_still_unsupported_rules() {
    let changed =
        r#"{"event":"pull_request","action":"opened","base":"main","files":["src/lib.rs"]}"#;
    for (filters, expected) in [
        ("branches: [main, 'release/*']", Decision::Trigger),
        ("branches-ignore: [old]", Decision::Trigger),
        ("paths: ['src/**', '!src/lib.rs']", Decision::Skip),
        ("paths: ['**/*.rs']", Decision::Trigger),
        ("paths: ['src/*.rs']", Decision::Trigger),
        ("paths: ['src/[ab].rs']", Decision::Skip),
        ("paths: ['src/app?.rs']", Decision::Skip),
        ("paths: ['src/app+.rs']", Decision::Skip),
        (r"paths: ['src/file\?.rs']", Decision::Skip),
        ("paths-ignore: ['docs/**']", Decision::Trigger),
        ("types: [opened]", Decision::Trigger),
        ("future-filter: true", Decision::Unknown),
        ("paths: ['${{ github.ref }}']", Decision::Unknown),
    ] {
        let workflow = format!("on:\n  pull_request:\n    {filters}");
        assert_eq!(decision(&workflow, changed), expected, "{filters}");
    }
    assert_eq!(
        decision(
            "on: {pull_request: {branches: [stable], paths: ['**.rs'], types: [opened]}}",
            changed,
        ),
        Decision::Skip
    );
    assert_eq!(
        decision(
            "on: {push: {paths-ignore: [docs]}}",
            r#"{"event":"push","files":[]}"#
        ),
        Decision::Skip
    );
}

#[test]
fn literal_matching_preserves_case_spaces_unicode_and_yaml_words() {
    let workflow = "on: {push: {branches: [off], paths: ['guide/naïve setup.md', on]}}";
    for file in ["guide/naïve setup.md", "on"] {
        let scenario = serde_json::json!({ "event": "push", "branch": "off", "files": [file] });
        assert_eq!(decision(workflow, &scenario.to_string()), Decision::Trigger);
    }
    assert_eq!(
        decision(
            workflow,
            r#"{"event":"push","branch":"Off","files":["on"]}"#
        ),
        Decision::Skip
    );
}

proptest! {
    #[test]
    fn changing_file_order_preserves_the_forecast_and_witness(
        files in prop::collection::vec("(docs|src)/[a-z]{1,8}\\.rs", 0..32),
        added_file in "src/[a-z]{1,8}\\.rs",
    ) {
        let workflow = parse_workflow("on: {push: {paths: ['src/**']}}").unwrap();
        let mut scenario = Scenario { event: Event::Push { branch: None }, files: Some(files) };
        let before = serde_json::to_vec(&evaluate(&workflow, &scenario)).unwrap();
        scenario.files.as_mut().unwrap().reverse();
        prop_assert_eq!(before, serde_json::to_vec(&evaluate(&workflow, &scenario)).unwrap());

        scenario.files.as_mut().unwrap().push(added_file);
        prop_assert_eq!(evaluate(&workflow, &scenario).decision, Decision::Trigger);
    }

    #[test]
    fn a_definitive_mismatch_survives_refining_unavailable_branches(
        branch in "[a-z]{1,12}",
    ) {
        let workflow = parse_workflow("on: {push: {branches: [main], paths: ['src/**']}}").unwrap();
        let mut scenario = Scenario {
            event: Event::Push { branch: None },
            files: Some(vec!["docs/notes".into()]),
        };
        prop_assert_eq!(evaluate(&workflow, &scenario).decision, Decision::Skip);
        scenario.event = Event::Push { branch: Some(branch) };
        prop_assert_eq!(evaluate(&workflow, &scenario).decision, Decision::Skip);
    }
}
