//! Offline workflow trigger forecasts from explicitly supplied event facts.

mod evaluate;
mod model;
mod parse;

pub use evaluate::{Check, Decision, Evidence, Forecast, Reason, Status, evaluate};
pub use model::{BranchSource, Event, Scenario, Workflow};
pub use parse::{ParseError, parse_scenario, parse_workflow};
