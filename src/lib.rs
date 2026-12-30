//! llm-cost-calc (Rust v0.2.0): offline LLM token-usage cost calculator.
//!
//! Pure Rust rewrite of the v0.1.0 Python CLI — same pricing table, report
//! math, renderers, exit codes and byte-identical output (with the version
//! string bumped). Zero dependencies.

pub mod cli;
pub mod csv;
pub mod helptext;
pub mod isodate;
pub mod json;
pub mod parsing;
pub mod pricing;
pub mod printable_table;
pub mod pyfmt;
pub mod pytext;
pub mod render;
pub mod report;

pub const VERSION: &str = "0.2.0";
pub const TOOL_NAME: &str = "llm-cost-calc";
