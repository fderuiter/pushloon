use serde::Serialize;

use crate::model::{BranchSource, Event, Filter, PathPattern, Scenario, Workflow};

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
    CustomActivities,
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
            | Self::DefaultActivity
            | Self::BranchMatched
            | Self::PathMatched => Status::Match,
            Self::EventNotDeclared
            | Self::OutsideDefaultActivities
            | Self::TagsOnly
            | Self::BranchNotMatched
            | Self::NoPathMatched
            | Self::NoChangedFiles => Status::Mismatch,
            Self::UnsupportedEvent
            | Self::MissingActivity
            | Self::CustomActivities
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
    Activity {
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
                checks.push(check_activity(action.as_deref(), trigger.custom_activity));
                (BranchSource::PullRequestBase, base.as_deref())
            }
            Event::Push { branch } => (BranchSource::PushBranch, branch.as_deref()),
            Event::Other(_) => unreachable!("only supported events have applicable checks"),
        };

        if trigger.tags_only {
            checks.push(Check::new(Reason::TagsOnly, Evidence::Event { event }));
        }
        if let Some(check) = check_branch(&trigger.branches, source, branch) {
            checks.push(check);
        }
        if let Some(check) = check_paths(&trigger.paths, scenario.files.as_deref()) {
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

fn check_activity(action: Option<&str>, custom: bool) -> Check<'_> {
    let reason = match action {
        _ if custom => Reason::CustomActivities,
        None => Reason::MissingActivity,
        Some(action) if DEFAULT_PR_ACTIVITIES.contains(&action) => Reason::DefaultActivity,
        Some(_) => Reason::OutsideDefaultActivities,
    };
    Check::new(reason, Evidence::Activity { action })
}

fn check_branch<'a>(
    filter: &'a Filter<String>,
    source: BranchSource,
    branch: Option<&'a str>,
) -> Option<Check<'a>> {
    let patterns = match filter {
        Filter::Absent => return None,
        Filter::Unsupported { key, pattern } => return Some(unsupported(key, pattern)),
        Filter::Include(patterns) => patterns,
    };
    let reason = match branch {
        None => Reason::MissingBranch,
        Some(branch) if patterns.iter().any(|pattern| pattern == branch) => Reason::BranchMatched,
        Some(_) => Reason::BranchNotMatched,
    };
    Some(Check::new(
        reason,
        Evidence::Branch {
            source,
            branch,
            patterns,
        },
    ))
}

fn check_paths<'a>(
    filter: &'a Filter<PathPattern>,
    files: Option<&'a [String]>,
) -> Option<Check<'a>> {
    if matches!(filter, Filter::Absent) {
        return None;
    }
    let file_count = files.map(<[String]>::len);
    let (key, pattern_names) = match filter {
        Filter::Include(patterns) => ("paths", patterns.iter().map(PathPattern::as_str).collect()),
        Filter::Unsupported { key, pattern } => (*key, vec![pattern.as_str()]),
        Filter::Absent => unreachable!("absent filters were handled above"),
    };
    let path_check = |reason, matched_file, matched_pattern| {
        Check::new(
            reason,
            Evidence::Path {
                key,
                patterns: pattern_names,
                file_count,
                matched_file,
                matched_pattern,
            },
        )
    };

    // The documented empty-diff rule applies to both paths and paths-ignore.
    if files.is_some_and(<[String]>::is_empty) {
        return Some(path_check(Reason::NoChangedFiles, None, None));
    }
    let patterns = match filter {
        Filter::Unsupported { key, pattern } => return Some(unsupported(key, pattern)),
        Filter::Include(patterns) => patterns,
        Filter::Absent => unreachable!("absent filters were handled above"),
    };
    let Some(files) = files else {
        return Some(path_check(Reason::MissingFiles, None, None));
    };

    // Index the comparison so matching directories and literals does not scan
    // every file for every pattern. Order also makes the witness reproducible.
    let mut sorted_files: Vec<&str> = files.iter().map(String::as_str).collect();
    sorted_files.sort_unstable();
    for pattern in patterns {
        let matched_file = match pattern {
            PathPattern::Literal(path) => sorted_files
                .binary_search(&path.as_str())
                .ok()
                .map(|index| sorted_files[index]),
            PathPattern::Directory { prefix, .. } => {
                let index = sorted_files.partition_point(|file| *file < prefix.as_str());
                sorted_files
                    .get(index)
                    .copied()
                    .filter(|file| file.starts_with(prefix))
            }
        };
        if let Some(file) = matched_file {
            return Some(path_check(
                Reason::PathMatched,
                Some(file),
                Some(pattern.as_str()),
            ));
        }
    }
    Some(path_check(Reason::NoPathMatched, None, None))
}

fn unsupported<'a>(key: &'static str, pattern: &'a str) -> Check<'a> {
    Check::new(Reason::UnsupportedFilter, Evidence::Filter { key, pattern })
}
