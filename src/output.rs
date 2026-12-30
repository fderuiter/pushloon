use std::io::{self, Write};

use pushloon::{BranchSource, Check, Decision, Evidence, Forecast, Reason, Status};
use serde::Serialize;

#[derive(Serialize)]
pub struct Report<'a> {
    pub schema_version: u32,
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

    pub fn write_terminal(&self, mut writer: impl Write) -> io::Result<()> {
        writeln!(writer, "Forecast for {}", self.event)?;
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
            Reason::TagsOnly => "Workflow's push filters apply only to tags.".into(),
            _ => format!("Workflow subscribes to {event}."),
        },
        Evidence::Activity { action } => match check.reason {
            Reason::CustomActivities => {
                "Custom pull request activity filters are unsupported.".into()
            }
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
            matched_file,
            matched_pattern,
            file_count,
            patterns,
            ..
        } => match (matched_file, matched_pattern, file_count) {
            (Some(file), Some(pattern), _) => format!("Changed file {file:?} matches {pattern:?}."),
            (_, _, None) => "Changed file list is unavailable.".into(),
            (_, _, Some(0)) => "The comparison has no changed files.".into(),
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
