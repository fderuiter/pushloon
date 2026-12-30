use crate::{
    pattern::Filter,
    platform::{DiffFacts, FILE_LIMIT},
};
use serde::Serialize;

use crate::model::{BranchSource, Event, Scenario, Workflow};

const DEFAULT_PR_ACTIVITIES: &[&str] = &["opened", "synchronize", "reopened"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Trigger,
    Skip,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Match,
    Mismatch,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    EventDeclared,
    EventNotDeclared,
    UnsupportedEvent,
    DefaultActivity,
    OutsideDefaultActivities,
    MissingActivity,
    ActivityIncluded,
    ActivityExcluded,
    BranchesOnly,
    FileLimit,
    CommitLimit,
    DiffTimeout,
    UncertainCount,
    TagPathsBypassed,
    TagsOnly,
    BranchMatched,
    BranchNotMatched,
    MissingBranch,
    PathMatched,
    NoPathMatched,
    NoChangedFiles,
    MissingFiles,
    UnsupportedFilter,
    UnsupportedEventOptions,
}

impl Reason {
    fn status(self) -> Status {
        match self {
            Self::EventDeclared
            | Self::ActivityIncluded
            | Self::CommitLimit
            | Self::DiffTimeout
            | Self::TagPathsBypassed
            | Self::DefaultActivity
            | Self::BranchMatched
            | Self::PathMatched => Status::Match,
            Self::EventNotDeclared
            | Self::OutsideDefaultActivities
            | Self::BranchesOnly
            | Self::ActivityExcluded
            | Self::TagsOnly
            | Self::BranchNotMatched
            | Self::NoPathMatched
            | Self::NoChangedFiles => Status::Mismatch,
            Self::UnsupportedEvent
            | Self::MissingActivity
            | Self::FileLimit
            | Self::UncertainCount
            | Self::MissingBranch
            | Self::MissingFiles
            | Self::UnsupportedFilter
            | Self::UnsupportedEventOptions => Status::Unknown,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Evidence<'a> {
    Event {
        event: &'a str,
    },
    Ref {
        key: &'static str,
        source: BranchSource,
        value: Option<&'a str>,
        patterns: &'a [String],
    },
    Activity {
        #[serde(skip_serializing_if = "Option::is_none")]
        types: Option<&'a [String]>,
        action: Option<&'a str>,
    },
    Branch {
        source: BranchSource,
        branch: Option<&'a str>,
        patterns: &'a [String],
    },
    Path {
        key: &'static str,
        patterns: Vec<&'a str>,
        file_count: Option<usize>,
        matched_file: Option<&'a str>,
        matched_pattern: Option<&'a str>,
    },
    Filter {
        key: &'static str,
        pattern: &'a str,
    },
    Options {
        keys: &'a [String],
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Check<'a> {
    pub status: Status,
    pub reason: Reason,
    #[serde(flatten)]
    pub evidence: Evidence<'a>,
}

impl<'a> Check<'a> {
    fn new(reason: Reason, evidence: Evidence<'a>) -> Self {
        Self {
            status: reason.status(),
            reason,
            evidence,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Forecast<'a> {
    pub decision: Decision,
    pub checks: Vec<Check<'a>>,
}

/// Evaluate one workflow against one event. A mismatch settles the conjunction
/// even when another applicable rule lacks evidence or is unsupported.
pub fn evaluate<'a>(workflow: &'a Workflow, scenario: &'a Scenario) -> Forecast<'a> {
    evaluate_with(workflow, scenario, DiffFacts::default())
}

pub fn evaluate_with<'a>(
    workflow: &'a Workflow,
    scenario: &'a Scenario,
    facts: DiffFacts,
) -> Forecast<'a> {
    let event = scenario.event.name();
    let (reason, trigger) = match workflow.events.get(event) {
        None => (Reason::EventNotDeclared, None),
        Some(_) if matches!(scenario.event, Event::Other(_)) => (Reason::UnsupportedEvent, None),
        Some(trigger) => (Reason::EventDeclared, Some(trigger)),
    };
    let mut checks = vec![Check::new(reason, Evidence::Event { event })];

    if let Some(trigger) = trigger {
        let (source, branch) = match &scenario.event {
            Event::PullRequest { action, base, .. } => {
                checks.push(check_activity(
                    action.as_deref(),
                    trigger.activities.as_deref(),
                ));
                (BranchSource::PullRequestBase, base.as_deref())
            }
            Event::Push { branch } => (BranchSource::PushBranch, branch.as_deref()),
            Event::Tag { tag } => (BranchSource::PushTag, Some(tag.as_str())),
            Event::Other(_) => unreachable!("only supported events have applicable checks"),
        };

        let tag = source == BranchSource::PushTag;
        let (filter, other, excluded) = if tag {
            (&trigger.tags, &trigger.branches, Reason::BranchesOnly)
        } else {
            (&trigger.branches, &trigger.tags, Reason::TagsOnly)
        };
        if matches!(filter, Filter::Absent) && !matches!(other, Filter::Absent) {
            checks.push(Check::new(excluded, Evidence::Event { event }));
        }
        if let Some(check) = check_branch(filter, source, branch) {
            checks.push(check);
        }
        if tag && !matches!(trigger.paths, Filter::Absent) {
            checks.push(Check::new(
                Reason::TagPathsBypassed,
                Evidence::Event { event },
            ));
        } else if let Some(check) = check_paths(&trigger.paths, scenario, facts) {
            checks.push(check);
        }
        if !trigger.unsupported_keys.is_empty() {
            checks.push(Check::new(
                Reason::UnsupportedEventOptions,
                Evidence::Options {
                    keys: &trigger.unsupported_keys,
                },
            ));
        }
    }

    let decision = if checks.iter().any(|check| check.status == Status::Mismatch) {
        Decision::Skip
    } else if checks.iter().any(|check| check.status == Status::Unknown) {
        Decision::Unknown
    } else {
        Decision::Trigger
    };
    Forecast { decision, checks }
}

fn check_activity<'a>(action: Option<&'a str>, types: Option<&'a [String]>) -> Check<'a> {
    let reason = match action {
        Some(action) if let Some(list) = types => {
            if list.iter().any(|t| t == action) {
                Reason::ActivityIncluded
            } else {
                Reason::ActivityExcluded
            }
        }
        None => Reason::MissingActivity,
        Some(action) if DEFAULT_PR_ACTIVITIES.contains(&action) => Reason::DefaultActivity,
        Some(_) => Reason::OutsideDefaultActivities,
    };
    Check::new(reason, Evidence::Activity { action, types })
}

fn check_branch<'a>(
    filter: &'a Filter,
    source: BranchSource,
    branch: Option<&'a str>,
) -> Option<Check<'a>> {
    let rules = match filter {
        Filter::Absent => return None,
        Filter::Unsupported { key, pattern } => return Some(unsupported(key, pattern)),
        Filter::Rules(rules) => rules,
    };
    let reason = match branch {
        None => Reason::MissingBranch,
        Some(branch) if rules.select(branch).0 => Reason::BranchMatched,
        Some(_) => Reason::BranchNotMatched,
    };
    let patterns = &rules.patterns;
    let evidence = if rules.ignore || source == BranchSource::PushTag {
        Evidence::Ref {
            source,
            key: rules.key,
            value: branch,
            patterns,
        }
    } else {
        Evidence::Branch {
            source,
            branch,
            patterns,
        }
    };
    Some(Check::new(reason, evidence))
}

fn check_paths<'a>(
    filter: &'a Filter,
    scenario: &'a Scenario,
    facts: DiffFacts,
) -> Option<Check<'a>> {
    let files = scenario.files.as_deref();
    let (key, patterns) = match filter {
        Filter::Absent => return None,
        Filter::Rules(r) => (r.key, r.patterns.iter().map(String::as_str).collect()),
        Filter::Unsupported { key, pattern } => (*key, vec![pattern.as_str()]),
    };
    let result = |reason, matched_file, matched_pattern| {
        Some(Check::new(
            reason,
            Evidence::Path {
                key,
                patterns,
                file_count: files.map(<[String]>::len),
                matched_file,
                matched_pattern,
            },
        ))
    };
    let push = matches!(scenario.event, Event::Push { .. });
    if facts.timeout {
        return result(Reason::DiffTimeout, None, None);
    }
    if push && facts.large_push() {
        return result(Reason::CommitLimit, None, None);
    }
    let Some(files) = files else {
        return result(Reason::MissingFiles, None, None);
    };
    if files.len() > FILE_LIMIT {
        return result(Reason::FileLimit, None, None);
    }
    let uncertain = push && facts.uncertain_count;
    if files.is_empty() {
        return result(
            if uncertain {
                Reason::UncertainCount
            } else {
                Reason::NoChangedFiles
            },
            None,
            None,
        );
    }
    let rules = match filter {
        Filter::Rules(r) => r,
        Filter::Unsupported { key, pattern } => return Some(unsupported(key, pattern)),
        Filter::Absent => unreachable!(),
    };
    let mut sorted: Vec<_> = files.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    for file in sorted {
        let (selected, pattern) = rules.select(file);
        if selected {
            return result(Reason::PathMatched, Some(file), pattern);
        }
    }
    result(
        if uncertain {
            Reason::UncertainCount
        } else {
            Reason::NoPathMatched
        },
        None,
        None,
    )
}

fn unsupported<'a>(key: &'static str, pattern: &'a str) -> Check<'a> {
    Check::new(Reason::UnsupportedFilter, Evidence::Filter { key, pattern })
}
