//! Offline workflow trigger forecasts from local event facts.

mod evaluate;
mod model;
mod parse;
mod pattern;
pub mod platform;

pub use evaluate::{Check, Decision, Evidence, Forecast, Reason, Status, evaluate, evaluate_with};
pub use model::{BranchSource, Event, Scenario, Workflow};
pub use parse::{ParseError, parse_scenario, parse_workflow};
