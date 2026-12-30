use proptest::prelude::*;
use pushloon::{
    Decision::{self, *},
    Event, Reason, Scenario, evaluate, evaluate_with, parse_scenario, parse_workflow,
    platform::DiffFacts,
};

fn push(filters: &str, files: &[&str]) -> Decision {
    let workflow = parse_workflow(&format!("on: {{push: {{{filters}}}}}")).unwrap();
    let scenario = Scenario {
        event: Event::Push {
            branch: Some("release/a/b".into()),
        },
        files: Some(files.iter().map(|s| s.to_string()).collect()),
    };
    evaluate(&workflow, &scenario).decision
}

#[test]
fn patterns_are_rooted_case_sensitive_and_separator_aware() {
    for (pattern, file, expected) in [
        ("*.js", "src/a.js", Skip),
        ("*.js", "a.js", Trigger),
        ("**/*.js", "a.js", Trigger),
        ("**/*.js", "x/y/a.js", Trigger),
        ("src/**/a*.rs", "src/a.rs", Trigger),
        ("src/**/a*.rs", "src/y/z/abc.rs", Trigger),
        ("src/**/a*.rs", "src/ba.rs", Skip),
        ("src/*", "src/a/b", Skip),
        ("**.rs", "x/a.rs", Trigger),
        ("**.rs", "a.RS", Skip),
        ("**", "line\nbreak", Trigger),
        ("*.jsx?", "index.js", Trigger),
        ("*.jsx?", "index.jsy", Skip),
        ("[AB][0-9]+", "A10", Trigger),
        ("[AB][0-9]+", "B", Skip),
        (r"file\?\+\*\[1\]", "file?+*[1]", Trigger),
        (r"\!file", "!file", Trigger),
        ("a.b", "axb", Skip),
        ("a(b)|c", "a(b)|c", Trigger),
        ("***", "a", Unknown),
    ] {
        assert_eq!(
            push(&format!("paths: ['{pattern}']"), &[file]),
            expected,
            "{pattern} / {file}"
        );
    }
}

#[test]
fn ordered_rules_apply_independently_to_each_name() {
    let rules = "paths: ['**', '!docs/**', 'docs/public/**', '!docs/public/tmp/**']";
    assert_eq!(push(rules, &["docs/public/a", "docs/private"]), Trigger);
    assert_eq!(push(rules, &["docs/public/tmp/a", "docs/private"]), Skip);
    assert_eq!(
        push("paths-ignore: ['docs/**','*.md']", &["docs/a", "a.md"]),
        Skip
    );
    assert_eq!(
        push("paths-ignore: ['docs/**','*.md']", &["docs/a", "src/a.md"]),
        Trigger
    );
    assert_eq!(push("branches: ['release/*']", &[]), Skip);
    assert_eq!(
        push("branches: ['**','!release/**','release/a/b']", &[]),
        Trigger
    );
    assert_eq!(
        push("branches-ignore: ['release/**'], paths: ['**']", &["file"]),
        Skip
    );
}

#[test]
fn tag_pushes_use_only_tag_filters() {
    let tag = parse_scenario(r#"{"event":"push","tag":"v12.3","files":[]}"#).unwrap();
    for (filters, expected) in [
        ("branches-ignore: [main]", Skip),
        ("tags: ['v[0-9]+.[0-9]+'], paths: ['src/**']", Trigger),
        ("tags: ['v*','!v12*']", Skip),
        ("tags-ignore: ['v1*']", Skip),
        (
            "branches: [main], tags-ignore: [dev], paths-ignore: ['**']",
            Trigger,
        ),
    ] {
        let workflow = parse_workflow(&format!("on: {{push: {{{filters}}}}}")).unwrap();
        assert_eq!(evaluate(&workflow, &tag).decision, expected);
    }
    assert!(parse_scenario(r#"{"event":"push","tag":"v1","branch":"main"}"#).is_err());
}

#[test]
fn activity_lists_replace_defaults() {
    let workflow = parse_workflow("on: {pull_request: {types: [closed, labeled]}}").unwrap();
    for (action, expected) in [
        (Some("closed"), Trigger),
        (Some("opened"), Skip),
        (None, Unknown),
    ] {
        let event = Event::PullRequest {
            action: action.map(str::to_string),
            base: None,
            head: None,
        };
        assert_eq!(
            evaluate(&workflow, &Scenario { event, files: None }).decision,
            expected
        );
    }
}

#[test]
fn malformed_filters_are_diagnostics_even_after_unsupported_rules() {
    for filter in [
        "paths: ['!a']",
        "branches: ['!']",
        "tags: ['v[9-0]']",
        "paths: ['***','x[']",
        "paths: ['?x']",
        "paths: ['a++']",
        "paths: ['[]']",
        r"paths: ['x\']",
        "paths-ignore: ['!docs']",
        "paths: [a], paths-ignore: [b]",
    ] {
        assert!(
            parse_workflow(&format!("on: {{push: {{{filter}}}}}")).is_err(),
            "{filter}"
        );
    }
}

#[test]
fn file_window_never_uses_local_order() {
    let workflow = parse_workflow("on: {push: {paths: [a]}}").unwrap();
    for (size, expected) in [(2999, Trigger), (3000, Trigger), (3001, Unknown)] {
        let mut files: Vec<_> = (1..size).map(|i| format!("file{i}")).collect();
        files.push("a".into());
        let mut scenario = Scenario {
            event: Event::Push { branch: None },
            files: Some(files),
        };
        assert_eq!(evaluate(&workflow, &scenario).decision, expected);
        scenario.files.as_mut().unwrap().reverse();
        assert_eq!(evaluate(&workflow, &scenario).decision, expected);
    }
}

#[test]
fn push_fallback_is_strict_and_only_overrides_paths() {
    let workflow = parse_workflow("on: {push: {branches: [main], paths: [a]}}").unwrap();
    let scenario = parse_scenario(r#"{"event":"push","branch":"main","files":["b"]}"#).unwrap();
    for (count, expected) in [(999, Skip), (1000, Skip), (1001, Trigger)] {
        let facts = DiffFacts {
            push_commits: Some(count),
            ..Default::default()
        };
        assert_eq!(
            evaluate_with(&workflow, &scenario, facts).decision,
            expected
        );
    }
    let timeout = DiffFacts {
        timeout: true,
        ..Default::default()
    };
    assert_eq!(
        evaluate_with(&workflow, &scenario, timeout)
            .checks
            .last()
            .unwrap()
            .reason,
        Reason::DiffTimeout
    );
    let wrong = parse_scenario(r#"{"event":"push","branch":"other"}"#).unwrap();
    assert_eq!(evaluate_with(&workflow, &wrong, timeout).decision, Skip);
}

proptest! {
    #[test]
    fn unrelated_ignored_files_never_cancel_an_included_file(name in "[a-z]{1,15}",ignored in prop::collection::vec("docs/[a-z]{1,8}",0..10)){
        let mut files:Vec<_>=ignored.iter().map(String::as_str).collect();
        files.push(&name);
        for filters in ["paths: ['**','!docs/**']","paths-ignore: ['docs/**']"] {
            prop_assert_eq!(push(filters,&files),Trigger);
        }
    }
}
