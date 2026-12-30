mod comparison;
mod git;
mod input;
mod output;

use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use pushloon::evaluate_with;

use crate::{
    comparison::Inputs,
    output::{Report, WorkflowReport},
};

#[derive(Parser)]
#[command(version, about = "PushLoon — Know before you push.")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Forecast from local Git commits or an explicit JSON scenario
    Forecast(Options),
}

#[derive(clap::Args)]
#[command(
    after_help = "Examples:\n  pushloon forecast --event pull_request --base main --head HEAD --action opened\n  pushloon forecast --event push --before HEAD~1 --after HEAD --branch main\n  pushloon forecast --workflows .github/workflows --scenario event.json"
)]
struct Options {
    /// Read workflow files from this directory instead of the head/after commit
    #[arg(long)]
    workflows: Option<PathBuf>,
    /// JSON event and file facts (requires --workflows, no Git)
    #[arg(long,conflicts_with_all=["repo","event","branch","tag","base","head","action","before","after","new_branch","first_pushed"])]
    scenario: Option<PathBuf>,
    /// Discover Git repository from this directory [default: current directory]
    #[arg(long)]
    repo: Option<PathBuf>,
    /// Git comparison event
    #[arg(long,value_parser=["push","pull_request"])]
    event: Option<String>,
    /// Pushed branch or PR target name (defaults to resolved local branch if known)
    #[arg(long, conflicts_with = "tag")]
    branch: Option<String>,
    /// Pushed tag name (path filters do not apply)
    #[arg(long, conflicts_with = "new_branch")]
    tag: Option<String>,
    /// PR target revision
    #[arg(long)]
    base: Option<String>,
    /// PR source revision
    #[arg(long)]
    head: Option<String>,
    /// PR activity such as opened or synchronize (unknown if omitted)
    #[arg(long)]
    action: Option<String>,
    /// Previous push revision (omit for unavailable comparison)
    #[arg(long, conflicts_with = "new_branch")]
    before: Option<String>,
    /// Proposed push revision
    #[arg(long)]
    after: Option<String>,
    /// Forecast a branch creation
    #[arg(long)]
    new_branch: bool,
    /// Oldest newly pushed commit, with one parent
    #[arg(long, requires = "new_branch")]
    first_pushed: Option<String>,
    /// Supply the event commit count instead of a local estimate
    #[arg(long)]
    push_commits: Option<u64>,
    /// Model a known GitHub diff timeout
    #[arg(long)]
    diff_timeout: bool,
    /// Show all rule checks
    #[arg(long, conflicts_with = "json")]
    detailed: bool,
    /// Print a versioned JSON report
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let Command::Forecast(options) = Cli::parse().command;
    let Inputs {
        scenario,
        workflows,
        comparison,
        source,
        facts,
    } = match comparison::load(&options) {
        Ok(inputs) => inputs,
        Err(error) => {
            print_error(&error.to_string());
            return ExitCode::from(error.exit_code);
        }
    };
    let report = Report {
        schema_version: 1,
        workflow_source: source,
        comparison,
        event: scenario.event.name(),
        workflows: workflows
            .iter()
            .map(|(file, workflow)| WorkflowReport {
                file,
                forecast: evaluate_with(workflow, &scenario, facts),
            })
            .collect(),
    };

    let mut stdout = io::stdout().lock();
    let result = if options.json {
        report.write_json(&mut stdout)
    } else {
        report.write_terminal(&mut stdout, options.detailed)
    };
    if let Err(error) = result.and_then(|()| stdout.flush()) {
        print_error(&format!("cannot write forecast: {error}"));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn print_error(message: &str) {
    // Parser diagnostics may quote untrusted input. Keep control and bidi
    // formatting characters from changing how the terminal displays the error.
    let mut safe = String::new();
    for ch in message.chars() {
        if ch.is_control()
            || matches!(ch, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            safe.extend(ch.escape_unicode());
        } else {
            safe.push(ch);
        }
    }
    let _ = writeln!(io::stderr().lock(), "error: {safe}");
}
