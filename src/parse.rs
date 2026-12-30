use std::{collections::BTreeMap, error::Error, fmt};

use serde::Deserialize;
use serde_json::{Map, Value};
use serde_saphyr::{DuplicateKeyPolicy, MergeKeyPolicy};

use crate::model::{Event, Filter, PathPattern, Scenario, Trigger, Workflow, is_repo_path};

#[derive(Debug)]
pub struct ParseError(String);

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for ParseError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScenarioInput {
    event: String,
    branch: Option<String>,
    action: Option<String>,
    base: Option<String>,
    head: Option<String>,
    files: Option<Vec<String>>,
}

/// Parse a scenario JSON object and validate its supplied facts.
pub fn parse_scenario(source: &str) -> Result<Scenario, ParseError> {
    if !source.trim_ascii_start().starts_with('{') {
        return Err(ParseError("expected a JSON object for the scenario".into()));
    }
    let input: ScenarioInput =
        serde_json::from_str(source).map_err(|error| ParseError(error.to_string()))?;
    if !is_event_name(&input.event) {
        return Err(ParseError(
            "event must be a lowercase event identifier".into(),
        ));
    }
    for (field, branch) in [
        ("branch", &input.branch),
        ("base", &input.base),
        ("head", &input.head),
    ] {
        if let Some(branch) = branch
            && (!is_repo_path(branch)
                || branch.chars().any(char::is_whitespace)
                || branch.chars().any(char::is_control))
        {
            return Err(ParseError(format!("{field} must be a short branch name")));
        }
    }
    if let Some(action) = &input.action
        && !is_event_name(action)
    {
        return Err(ParseError(
            "action must be a lowercase activity identifier".into(),
        ));
    }

    let event = match input.event.as_str() {
        "push" if input.action.is_some() || input.base.is_some() || input.head.is_some() => {
            return Err(ParseError(
                "push uses branch in place of action, base or head".into(),
            ));
        }
        "push" => Event::Push {
            branch: input.branch,
        },
        "pull_request" if input.branch.is_some() => {
            return Err(ParseError(
                "pull_request uses base and head in place of branch".into(),
            ));
        }
        "pull_request" => Event::PullRequest {
            action: input.action,
            base: input.base,
            head: input.head,
        },
        _ => Event::Other(input.event),
    };

    if let Some(files) = &input.files
        && let Some(index) = files.iter().position(|file| !is_repo_path(file))
    {
        return Err(ParseError(format!(
            "files[{index}] must be a repository-relative file path with no empty, . or .. components"
        )));
    }

    Ok(Scenario {
        event,
        files: input.files,
    })
}

#[derive(Deserialize)]
struct WorkflowInput {
    on: Value,
}

/// Parse one YAML document and validate the workflow's trigger configuration.
pub fn parse_workflow(source: &str) -> Result<Workflow, ParseError> {
    let options = serde_saphyr::options! {
        duplicate_keys: DuplicateKeyPolicy::Error,
        merge_keys: MergeKeyPolicy::Error,
        strict_booleans: true,
        reject_unsupported_tags: true,
        reject_tagged_field_names: true,
        with_snippet: false,
        budget: serde_saphyr::budget! {
            max_depth: 64,
            max_total_scalar_bytes: 2 * 1024 * 1024,
        },
    };
    let input: WorkflowInput = serde_saphyr::from_str_with_options(source, options)
        .map_err(|error| ParseError(error.to_string()))?;
    let mut events = BTreeMap::new();
    match input.on {
        Value::String(event) => insert_event(&mut events, event, Value::Null)?,
        Value::Array(names) => {
            for name in names {
                let Value::String(name) = name else {
                    return Err(ParseError("on must list event names as strings".into()));
                };
                insert_event(&mut events, name, Value::Null)?;
            }
        }
        Value::Object(configs) => {
            for (name, config) in configs {
                insert_event(&mut events, name, config)?;
            }
        }
        _ => {
            return Err(ParseError(
                "on must be an event name, sequence or mapping".into(),
            ));
        }
    }
    if events.is_empty() {
        return Err(ParseError("on must declare at least one event".into()));
    }
    Ok(Workflow { events })
}

fn is_event_name(name: &str) -> bool {
    name.starts_with(|ch: char| ch.is_ascii_lowercase())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn insert_event(
    events: &mut BTreeMap<String, Trigger>,
    name: String,
    config: Value,
) -> Result<(), ParseError> {
    if !is_event_name(&name) {
        return Err(ParseError(format!("invalid event name under on: {name:?}")));
    }
    if events.contains_key(&name) {
        return Err(ParseError(format!("duplicate event under on: {name}")));
    }
    let trigger = match (&*name, config) {
        (_, Value::Null) => Trigger::default(),
        ("push" | "pull_request", Value::Object(config)) => parse_trigger(&name, config)?,
        (_, Value::Object(_)) => Trigger::default(),
        ("schedule", Value::Array(_)) => Trigger::default(),
        _ => {
            return Err(ParseError(format!(
                "on.{name} must have an event configuration or be null"
            )));
        }
    };
    events.insert(name, trigger);
    Ok(())
}

fn parse_trigger(event: &str, mut config: Map<String, Value>) -> Result<Trigger, ParseError> {
    let branches = take_filter(
        event,
        &mut config,
        "branches",
        "branches-ignore",
        |pattern| is_literal(&pattern).then_some(pattern),
    )?;
    let paths = take_filter(event, &mut config, "paths", "paths-ignore", path_pattern)?;

    let tags_only = if event == "push" {
        let tags = take_filter::<()>(event, &mut config, "tags", "tags-ignore", |_| None)?;
        !matches!(tags, Filter::Absent) && matches!(branches, Filter::Absent)
    } else {
        false
    };
    let custom_activity =
        event == "pull_request" && take_strings(event, &mut config, "types")?.is_some();

    Ok(Trigger {
        branches,
        paths,
        tags_only,
        custom_activity,
        unsupported_keys: config.into_iter().map(|(key, _)| key).collect(),
    })
}

fn take_strings(
    event: &str,
    config: &mut Map<String, Value>,
    key: &str,
) -> Result<Option<Vec<String>>, ParseError> {
    let Some(value) = config.remove(key) else {
        return Ok(None);
    };
    let invalid = || {
        ParseError(format!(
            "on.{event}.{key} must be a non-empty sequence of non-empty strings"
        ))
    };
    let Value::Array(values) = value else {
        return Err(invalid());
    };
    if values.is_empty() {
        return Err(invalid());
    }
    values
        .into_iter()
        .map(|item| match item {
            Value::String(item) if !item.is_empty() => Ok(item),
            _ => Err(invalid()),
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn take_filter<T>(
    event: &str,
    config: &mut Map<String, Value>,
    include: &'static str,
    ignore: &'static str,
    parse_pattern: impl Fn(String) -> Option<T>,
) -> Result<Filter<T>, ParseError> {
    let positive = take_strings(event, config, include)?;
    let negative = take_strings(event, config, ignore)?;
    match (positive, negative) {
        (None, None) => Ok(Filter::Absent),
        (Some(_), Some(_)) => Err(ParseError(format!(
            "on.{event} cannot combine {include} and {ignore}"
        ))),
        (None, Some(patterns)) => Ok(Filter::Unsupported {
            key: ignore,
            pattern: patterns
                .into_iter()
                .next()
                .expect("validated non-empty sequence"),
        }),
        (Some(patterns), None) => {
            let mut parsed = Vec::new();
            for pattern in patterns {
                match parse_pattern(pattern.clone()) {
                    Some(pattern) => parsed.push(pattern),
                    None => {
                        return Ok(Filter::Unsupported {
                            key: include,
                            pattern,
                        });
                    }
                }
            }
            Ok(Filter::Include(parsed))
        }
    }
}

fn is_literal(pattern: &str) -> bool {
    !pattern.starts_with('!')
        && !pattern.contains(['*', '?', '+', '[', ']', '\\', '\0'])
        && !pattern.contains("${{")
}

fn path_pattern(pattern: String) -> Option<PathPattern> {
    if let Some(directory) = pattern.strip_suffix("/**") {
        if is_literal(directory) && is_repo_path(directory) {
            let prefix = format!("{directory}/");
            return Some(PathPattern::Directory { prefix, pattern });
        }
        return None;
    }
    (is_literal(&pattern) && is_repo_path(&pattern)).then_some(PathPattern::Literal(pattern))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_yaml_on_in_all_three_forms() {
        for source in [
            "on: push",
            "'on': [push, pull_request]",
            "on: {push: null, schedule: [{cron: '0 0 * * *'}]}",
            "on:\n  push: {}\n  pull_request:",
        ] {
            let workflow = parse_workflow(source).unwrap();
            assert!(workflow.events.contains_key("push"), "{source}");
        }
    }

    #[test]
    fn rejects_malformed_trigger_configuration() {
        for source in [
            "",
            "jobs: {}",
            "- push",
            "on: false",
            "on: []",
            "on: [push, 10]",
            "on: [push, push]",
            "on: {push: [], pull_request: {}}",
            "on: {push: {branches: main}}",
            "on: {push: {paths: [null]}}",
            "on: {push: {paths: [], branches: [main]}}",
            "on: {push: {branches: [main], branches-ignore: [old]}}",
            "on: {push: {tags: [v1], tags-ignore: [v2]}}",
            "on: {pull_request: {types: [false]}}",
            "on: {push: {}, push: {}}",
            "on: {push: {paths: [a], paths: [b]}}",
            "on: push\n'on': pull_request",
            "on: push\n---\non: pull_request",
            "on: !unknown push",
            "triggers: &trigger {on: push}\n<<: *trigger",
            "on: [push",
        ] {
            assert!(parse_workflow(source).is_err(), "{source:?}");
        }
    }

    #[test]
    fn yaml_budgets_bound_nested_and_recursive_inputs() {
        let deep = "[".repeat(100) + "0" + &"]".repeat(100);
        assert!(parse_workflow(&format!("on: push\njobs: {deep}")).is_err());
        assert!(parse_workflow("on: &recursive [*recursive]").is_err());
    }

    #[test]
    fn rejects_malformed_or_ambiguous_scenarios() {
        for source in [
            "[]",
            r#"["push",null,null,null,null,null]"#,
            "{}",
            r#"{"event":null}"#,
            r#"{"event":"pull_request","base":"main","base":"stable"}"#,
            r#"{"event":"pull_request","bas":"main"}"#,
            r#"{"event":"push","base":"main"}"#,
            r#"{"event":"pull_request","branch":"main"}"#,
            r#"{"event":"pull_request","files":"docs.md"}"#,
            r#"{"event":"pull_request","files":[null]}"#,
            r#"{"event":"push","files":["/tmp/a"]}"#,
            r#"{"event":"push","files":["dir/../a"]}"#,
            r#"{"event":"push","files":["dir/"]}"#,
            r#"{"event":"push","files":[""]}"#,
            r#"{"event":"push",}"#,
        ] {
            assert!(parse_scenario(source).is_err(), "{source}");
        }
    }

    #[test]
    fn preserves_the_difference_between_unavailable_and_empty_comparisons() {
        for source in [r#"{"event":"push"}"#, r#"{"event":"push","files":null}"#] {
            assert_eq!(parse_scenario(source).unwrap().files, None);
        }
        assert_eq!(
            parse_scenario(r#"{"event":"push","files":[]}"#)
                .unwrap()
                .files,
            Some(vec![])
        );
    }
}
