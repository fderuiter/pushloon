use std::collections::BTreeMap;

use crate::pattern::Filter;
use serde::Serialize;

/// Event facts provided by the caller.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Push {
        branch: Option<String>,
    },
    Tag {
        tag: String,
    },
    PullRequest {
        action: Option<String>,
        base: Option<String>,
        head: Option<String>,
    },
    Other(String),
}

impl Event {
    pub fn name(&self) -> &str {
        match self {
            Self::Push { .. } | Self::Tag { .. } => "push",
            Self::PullRequest { .. } => "pull_request",
            Self::Other(name) => name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchSource {
    PushBranch,
    PullRequestBase,
    PushTag,
}

/// The facts for one hypothetical event, including the supplied comparison.
#[derive(Debug, PartialEq, Eq)]
pub struct Scenario {
    pub event: Event,
    /// None means the comparison is unavailable. An empty vector is a known empty diff.
    pub files: Option<Vec<String>>,
}

/// Parsed workflow trigger configuration. Job definitions are outside this model.
#[derive(Debug)]
pub struct Workflow {
    pub(crate) events: BTreeMap<String, Trigger>,
}

#[derive(Debug, Default)]
pub(crate) struct Trigger {
    pub branches: Filter,
    pub tags: Filter,
    pub paths: Filter,
    pub activities: Option<Vec<String>>,
    pub unsupported_keys: Vec<String>,
}

pub(crate) fn is_repo_path(path: &str) -> bool {
    !path.contains('\0') && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
