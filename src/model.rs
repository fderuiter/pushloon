use std::collections::BTreeMap;

use serde::Serialize;

/// Event facts provided by the caller. A push represents a branch push.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Push {
        branch: Option<String>,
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
            Self::Push { .. } => "push",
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
}

/// The facts for one hypothetical event, including the supplied comparison.
#[derive(Debug, PartialEq, Eq)]
pub struct Scenario {
    pub event: Event,
    /// None means the comparison is unavailable. An empty vector is a known empty diff.
    pub files: Option<Vec<String>>,
}

/// Parsed workflow trigger configuration. Job definitions are outside this model.
#[derive(Debug, PartialEq, Eq)]
pub struct Workflow {
    pub(crate) events: BTreeMap<String, Trigger>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Trigger {
    pub branches: Filter<String>,
    pub paths: Filter<PathPattern>,
    pub custom_activity: bool,
    pub tags_only: bool,
    pub unsupported_keys: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter<T> {
    #[default]
    Absent,
    Include(Vec<T>),
    Unsupported {
        key: &'static str,
        pattern: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PathPattern {
    Literal(String),
    Directory { pattern: String, prefix: String },
}

impl PathPattern {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Literal(pattern) | Self::Directory { pattern, .. } => pattern,
        }
    }
}

pub(crate) fn is_repo_path(path: &str) -> bool {
    !path.contains('\0') && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
