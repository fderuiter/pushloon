use std::io::{self, Write};

use crate::comparison::{Comparison, Source};
use pushloon::{BranchSource, Check, Decision, Evidence, Forecast, Reason, Status};
use serde::Serialize;

#[derive(Serialize)]
pub struct Report<'a> {
    pub schema_version: u32,
    pub workflow_source: Source,
    pub comparison: Comparison,
    pub event: &'a str,
    pub workflows: Vec<WorkflowReport<'a>>,
}

#[derive(Serialize)]
pub struct WorkflowReport<'a> {
    pub file: &'a str,
    #[serde(flatten)]
    pub forecast: Forecast<'a>,
}

impl Report<'_> {
    pub fn write_json(&self, mut writer: impl Write) -> io::Result<()> {
        serde_json::to_writer(&mut writer, self)?;
        writeln!(writer)
    }

    pub fn write_terminal(&self, mut writer: impl Write, detailed: bool) -> io::Result<()> {
        writeln!(writer, "Forecast for {}", self.event)?;
        match &self.workflow_source {
            Source::Directory => writeln!(writer, "Workflows from --workflows directory")?,
            Source::Revision { commit } => writeln!(writer, "Workflows at {}", &commit[..12])?,
        }
        let c = &self.comparison;
        let strategy = match c.strategy {
            "merge_base" => "PR merge base",
            "new_branch_parent" => "New branch parent",
            "endpoints" => "Push endpoints",
            "supplied" => "Supplied files",
            _ => "Tag push",
        };
        write!(writer, "{strategy} · {}", c.state.replace('_', " "))?;
        if let (Some(a), Some(b)) = (&c.diff_start, &c.head) {
            write!(writer, " · {} → {}", &a[..12], &b[..12])?;
        }
        if let Some(n) = c.file_count {
            write!(
                writer,
                " · {n} changed path{}",
                if n == 1 { "" } else { "s" }
            )?;
        }
        if let Some(n) = c.push_commits {
            let source = if c.count_source == Some("reachable_difference") {
                "local estimate"
            } else {
                "supplied"
            };
            write!(
                writer,
                " · {n} commit{} ({source})",
                if n == 1 { "" } else { "s" }
            )?;
        }
        writeln!(writer)?;
        for note in &c.notes {
            writeln!(writer, "  {note}")?;
        }
        if self.workflows.is_empty() {
            return writeln!(writer, "No workflow files found.");
        }

        let mut totals = [0; 3];
        for workflow in &self.workflows {
            let (label, status, index) = match workflow.forecast.decision {
                Decision::Trigger => ("TRIGGER", Status::Match, 0),
                Decision::Skip => ("SKIP", Status::Mismatch, 1),
                Decision::Unknown => ("UNKNOWN", Status::Unknown, 2),
            };
            totals[index] += 1;
            writeln!(writer, "{label:7}  {:?}", workflow.file)?;
            let checks = &workflow.forecast.checks;
            if detailed {
                for check in checks {
                    writeln!(writer, "         {:?} · {}", check.status, describe(check))?;
                }
                continue;
            }
            let has_matching_filter = checks
                .iter()
                .any(|check| matches!(check.reason, Reason::BranchMatched | Reason::PathMatched));
            for check in checks.iter().filter(|check| check.status == status) {
                if check.reason == Reason::EventDeclared && checks.len() > 1
                    || check.reason == Reason::DefaultActivity && has_matching_filter
                {
                    continue;
                }
                writeln!(writer, "         {}", describe(check))?;
            }
        }
        writeln!(
            writer,
            "\n{} trigger · {} skip · {} unknown",
            totals[0], totals[1], totals[2]
        )
    }
}

fn describe(check: &Check<'_>) -> String {
    match &check.evidence {
        Evidence::Event { event } => match check.reason {
            Reason::EventNotDeclared => format!("Workflow does not subscribe to {event}."),
            Reason::UnsupportedEvent => {
                format!("Forecasting {event} is outside the supported scope.")
            }
            Reason::BranchesOnly => "Workflow's push filters apply only to branches.".into(),
            Reason::TagPathsBypassed => "Tag pushes bypass path filters.".into(),
            Reason::TagsOnly => "Workflow's push filters apply only to tags.".into(),
            _ => format!("Workflow subscribes to {event}."),
        },
        Evidence::Ref {
            key,
            value,
            patterns,
            ..
        } => format!(
            "Ref {:?} {} {key} {patterns:?}.",
            value.unwrap_or("(unknown)"),
            match check.status {
                Status::Match => "passes",
                Status::Mismatch => "fails",
                Status::Unknown => "cannot be checked against",
            }
        ),
        Evidence::Activity { action, types } => match check.reason {
            Reason::ActivityIncluded | Reason::ActivityExcluded => format!(
                "Activity {:?} {} in {:?}.",
                action.unwrap_or_default(),
                if check.status == Status::Match {
                    "is"
                } else {
                    "is not"
                },
                types.unwrap_or_default()
            ),
            Reason::MissingActivity => "Pull request activity is unavailable.".into(),
            Reason::OutsideDefaultActivities => format!(
                "Activity {:?} is outside the default pull request activities.",
                action.unwrap_or_default()
            ),
            _ => format!(
                "Activity {:?} is a default pull request activity.",
                action.unwrap_or_default()
            ),
        },
        Evidence::Branch {
            source,
            branch,
            patterns,
        } => {
            let label = match source {
                BranchSource::PushTag => "Pushed tag",
                BranchSource::PushBranch => "Pushed branch",
                BranchSource::PullRequestBase => "PR base branch",
            };
            match branch {
                None => format!("{label} is unavailable."),
                Some(branch) if check.status == Status::Match => {
                    format!("{label} {branch:?} matches the branch filter.")
                }
                Some(branch) => format!("{label} {branch:?} does not match {patterns:?}."),
            }
        }
        Evidence::Path {
            key,
            matched_file,
            matched_pattern,
            file_count,
            patterns,
            ..
        } => match (matched_file, matched_pattern, file_count) {
            _ if check.reason == Reason::FileLimit => format!(
                "More than {} paths; GitHub order unknown.",
                pushloon::platform::FILE_LIMIT
            ),
            _ if check.reason == Reason::CommitLimit => "Large push bypasses path filters.".into(),
            _ if check.reason == Reason::DiffTimeout => {
                "GitHub diff timeout bypasses path filters.".into()
            }
            _ if check.reason == Reason::UncertainCount => "Push size fallback is unknown.".into(),
            (Some(file), None, _) => format!("Changed file {file:?} is not ignored."),
            (Some(file), Some(pattern), _) => format!("Changed file {file:?} matches {pattern:?}."),
            (_, _, None) => "Changed file list is unavailable.".into(),
            (_, _, Some(0)) => "The comparison has no changed files.".into(),
            _ if *key == "paths-ignore" => format!("All changed files ignored by {patterns:?}."),
            (_, _, Some(1)) => format!("The changed file does not match {patterns:?}."),
            (_, _, Some(count)) => {
                format!("None of the {count} changed files match {patterns:?}.")
            }
        },
        Evidence::Filter { key, pattern } => {
            format!("Unsupported {key} filter at pattern {pattern:?}.")
        }
        Evidence::Options { keys } => format!("Unsupported event options {keys:?}."),
    }
}
