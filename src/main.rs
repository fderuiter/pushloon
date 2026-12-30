mod input;
mod output;

use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use pushloon::evaluate;

use crate::{
    input::{load_scenario, load_workflows},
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
    /// Forecast workflow trigger eligibility for one local event scenario
    Forecast {
        /// Directory of immediate .yml and .yaml workflow files
        #[arg(long, value_name = "DIRECTORY")]
        workflows: PathBuf,

        /// JSON file describing the event and available comparison facts
        #[arg(long, value_name = "FILE")]
        scenario: PathBuf,

        /// Print a versioned JSON report to stdout
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let Cli {
        command:
            Command::Forecast {
                workflows,
                scenario,
                json,
            },
    } = Cli::parse();
    let inputs = load_scenario(&scenario)
        .and_then(|scenario| load_workflows(&workflows).map(|workflows| (scenario, workflows)));
    let (scenario, workflows) = match inputs {
        Ok(inputs) => inputs,
        Err(error) => {
            print_error(&error.to_string());
            return ExitCode::from(error.exit_code);
        }
    };
    let report = Report {
        schema_version: 1,
        event: scenario.event.name(),
        workflows: workflows
            .iter()
            .map(|(file, workflow)| WorkflowReport {
                file,
                forecast: evaluate(workflow, &scenario),
            })
            .collect(),
    };

    let mut stdout = io::stdout().lock();
    let result = if json {
        report.write_json(&mut stdout)
    } else {
        report.write_terminal(&mut stdout)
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
