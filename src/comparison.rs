use crate::{
    Options,
    git::Git,
    input::{InputError, Workflows, invalid, load_scenario, load_workflows},
};
use pushloon::{
    Event, Scenario,
    platform::{DiffFacts, FILE_LIMIT},
};
use serde::Serialize;

use std::path::Path;

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Directory,
    Revision { commit: String },
}

#[derive(Serialize)]
pub struct Comparison {
    pub strategy: &'static str,
    pub base: Option<String>,
    pub head: Option<String>,
    pub diff_start: Option<String>,
    pub file_count: Option<usize>,
    pub diff_timeout: bool,
    pub push_commits: Option<u64>,
    pub count_source: Option<&'static str>,
    pub state: &'static str,
    pub notes: Vec<&'static str>,
}

pub struct Inputs {
    pub scenario: Scenario,
    pub workflows: Workflows,
    pub source: Source,
    pub comparison: Comparison,
    pub facts: DiffFacts,
}

pub fn load(opt: &Options) -> Result<Inputs, InputError> {
    let mut report = Comparison {
        strategy: "supplied",
        base: None,
        head: None,
        diff_start: None,
        file_count: None,
        diff_timeout: opt.diff_timeout,
        push_commits: opt.push_commits,
        count_source: opt.push_commits.map(|_| "supplied"),
        state: "available",
        notes: vec![],
    };
    let mut facts = DiffFacts {
        timeout: opt.diff_timeout,
        push_commits: opt.push_commits,
        ..Default::default()
    };
    let (scenario, workflows, source) = if let Some(path) = &opt.scenario {
        let directory = opt
            .workflows
            .as_ref()
            .ok_or_else(|| invalid("--scenario requires --workflows"))?;
        (
            load_scenario(path)?,
            load_workflows(directory)?,
            Source::Directory,
        )
    } else {
        let git = Git(opt.repo.as_deref().unwrap_or(Path::new(".")));
        let scenario = compare(opt, &git, &mut report, &mut facts)?;
        let commit = report.head.clone().expect("Git comparison resolved head");
        if let Some(dir) = &opt.workflows {
            (scenario, load_workflows(dir)?, Source::Directory)
        } else {
            (
                scenario,
                git.workflows(&commit)?,
                Source::Revision { commit },
            )
        }
    };
    if opt.push_commits.is_some() && !matches!(scenario.event, Event::Push { .. }) {
        return Err(invalid("--push-commits requires a branch push"));
    }
    report.file_count = scenario.files.as_ref().map(Vec::len);
    report.state = match report.file_count {
        _ if matches!(scenario.event, Event::Tag { .. }) => "not_applicable",
        _ if facts.timeout || facts.large_push() => "bypassed",
        Some(n) if n > FILE_LIMIT => {
            report.notes.push("GitHub file order unavailable");
            "limited"
        }
        _ if facts.uncertain_count => "incomplete",
        Some(0) => "empty",
        Some(_) => "available",
        None if !report.notes.is_empty() => "incomplete",
        None => "unavailable",
    };
    Ok(Inputs {
        scenario,
        workflows,
        source,
        comparison: report,
        facts,
    })
}

fn compare(
    opt: &Options,
    git: &Git,
    report: &mut Comparison,
    facts: &mut DiffFacts,
) -> Result<Scenario, InputError> {
    let pr = match opt.event.as_deref() {
        Some("pull_request") => true,
        Some("push") => false,
        _ => {
            return Err(invalid(
                "supply --event push or pull_request, or --workflows and --scenario",
            ));
        }
    };
    if pr
        && (opt.after.is_some()
            || opt.before.is_some()
            || opt.tag.is_some()
            || opt.new_branch
            || opt.push_commits.is_some())
    {
        return Err(invalid(
            "pull_request uses --base and --head; remove push options",
        ));
    }
    if !pr && (opt.base.is_some() || opt.head.is_some() || opt.action.is_some()) {
        return Err(invalid(
            "push uses --before and --after; remove --base, --head and --action",
        ));
    }
    let (end, flag) = if pr {
        (&opt.head, "--head")
    } else {
        (&opt.after, "--after")
    };
    let end = end
        .as_deref()
        .ok_or_else(|| invalid(format!("missing {flag} revision")))?;
    let start = if pr {
        Some(
            opt.base
                .as_deref()
                .ok_or_else(|| invalid("missing --base revision"))?,
        )
    } else {
        opt.before.as_deref()
    };
    let shallow = git.shallow()?;
    let head = git.resolve(end, flag)?;
    report.head = Some(head.clone());
    let base = start
        .map(|s| git.resolve(s, if pr { "--base" } else { "--before" }))
        .transpose()?;
    report.base = base.clone();
    let branch = opt.branch.clone().or_else(|| {
        if opt.tag.is_some() {
            None
        } else {
            git.branch(if pr { start? } else { end })
        }
    });
    let event = if pr {
        Event::PullRequest {
            base: branch,
            action: opt.action.clone(),
            head: None,
        }
    } else if let Some(tag) = &opt.tag {
        Event::Tag { tag: tag.clone() }
    } else {
        Event::Push { branch }
    };
    event.validate().map_err(invalid)?;
    let mut scenario = Scenario { event, files: None };
    if opt.tag.is_some() {
        report.strategy = "tag";
        return Ok(scenario);
    }
    let Some(from) = diff_start(git, opt, report, pr, shallow, base, &head)? else {
        return Ok(scenario);
    };
    if !pr && facts.push_commits.is_none() {
        if !shallow || from == head {
            facts.push_commits = git.count(&from, &head);
        }
        report.push_commits = facts.push_commits;
        if facts.push_commits.is_some() {
            report.count_source = Some("reachable_difference");
        } else {
            facts.uncertain_count = true;
            report
                .notes
                .push("incomplete history; supply --push-commits to establish fallback");
        }
    }
    report.diff_start = Some(from.clone());
    scenario.files = git.changes(&from, &head)?;
    if scenario.files.is_none() {
        report
            .notes
            .push("comparison trees unavailable or Git output exceeded local limit");
    }
    Ok(scenario)
}

fn diff_start(
    git: &Git,
    opt: &Options,
    report: &mut Comparison,
    pr: bool,
    shallow: bool,
    base: Option<String>,
    head: &str,
) -> Result<Option<String>, InputError> {
    let from = if pr {
        report.strategy = "merge_base";
        if shallow {
            report
                .notes
                .push("shallow history cannot certify merge base");
            return Ok(None);
        }
        match git.merge_bases(base.as_deref().unwrap(), head).as_deref() {
            Ok([only]) => only.clone(),
            Ok(_) => {
                report.notes.push("multiple merge bases");
                return Ok(None);
            }
            Err(_) => {
                report
                    .notes
                    .push("no merge base: unrelated or incomplete history");
                return Ok(None);
            }
        }
    } else if opt.new_branch {
        report.strategy = "new_branch_parent";
        let Some(first) = &opt.first_pushed else {
            report
                .notes
                .push("supply --first-pushed to identify the new branch boundary");
            return Ok(None);
        };
        let first = git.resolve(first, "--first-pushed")?;
        report.base = Some(first.clone());
        if shallow || !git.ancestor(&first, head) {
            report
                .notes
                .push("cannot establish unique first pushed ancestor in complete history");
            return Ok(None);
        }
        let Some(parent) = git.single_parent(&first) else {
            report
                .notes
                .push("first pushed commit needs one known parent");
            return Ok(None);
        };
        parent
    } else {
        report.strategy = "endpoints";
        let Some(before) = base else {
            return Ok(None);
        };
        before
    };
    Ok(Some(from))
}
