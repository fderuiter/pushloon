//! <https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#git-diff-comparisons>
pub const FILE_LIMIT: usize = 3_000;
pub const PUSH_COMMIT_LIMIT: u64 = 1_000;

/// Evidence about platform behavior, separate from the local file list.
#[derive(Default, Debug, Clone, Copy)]
pub struct DiffFacts {
    pub push_commits: Option<u64>,
    pub timeout: bool,
    /// A local history walk could not establish whether fallback applies.
    pub uncertain_count: bool,
}

impl DiffFacts {
    pub fn large_push(self) -> bool {
        self.push_commits.is_some_and(|n| n > PUSH_COMMIT_LIMIT)
    }
}
