//! Command-line interface: `llm-cost-calc report|models|version`
//! (argparse-compatible behaviour: same options, help texts, error messages
//! and exit codes as v0.1.0).
//! Deliberate difference: long options must be spelled out in full (argparse's
//! unambiguous-prefix abbreviation is not supported).

use std::fs;
use std::io::Write;

use crate::helptext::{
    MODELS_HELP, MODELS_USAGE, REPORT_HELP, REPORT_USAGE, TOP_HELP, TOP_USAGE, VERSION_HELP,
    VERSION_USAGE,
};
use crate::json::py_float_repr;
use crate::parsing::{load_usage, InputError};
use crate::pricing::{builtin_pricing, load_pricing_file, PricingError, PricingTable};
use crate::pyfmt::parse_py_float;
use crate::pytext::{normalise_path, os_error_message, py_int_parse, py_repr_str};
use crate::render::{
    render_json, render_markdown, render_models_json, render_models_markdown, render_models_text,
    render_text,
};
use crate::report::build_report;
use crate::{TOOL_NAME, VERSION};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAIL: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

const FORMAT_CHOICES: &[&str] = &["text", "json", "markdown"];
const COMMAND_CHOICES: &[&str] = &["report", "models", "version"];

fn write_stdout(text: &str) {
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

fn write_stderr(text: &str) {
    let mut stderr = std::io::stderr();
    let _ = stderr.write_all(text.as_bytes());
    let _ = stderr.flush();
}

fn top_error(msg: &str) -> i32 {
    write_stderr(&format!("{TOP_USAGE}{TOOL_NAME}: error: {msg}\n"));
    EXIT_USAGE
}

fn sub_error(usage: &str, prog: &str, msg: &str) -> i32 {
    write_stderr(&format!("{usage}{prog}: error: {msg}\n"));
    EXIT_USAGE
}

fn report_error(msg: &str) -> i32 {
    write_stderr(&format!("{TOOL_NAME}: error: {msg}\n"));
    EXIT_USAGE
}

fn is_negative_number(tok: &str) -> bool {
    let Some(body) = tok.strip_prefix('-') else {
        return false;
    };
    if !body.is_empty() && body.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if let Some((int_part, frac)) = body.split_once('.') {
        return int_part.bytes().all(|b| b.is_ascii_digit())
            && !frac.is_empty()
            && frac.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn is_option_like(tok: &str) -> bool {
    tok.starts_with('-') && tok != "-" && !is_negative_number(tok) && !tok.contains(' ')
}

#[derive(Clone, Copy)]
enum OptKind {
    Value,
    Float,
    Int,
    Choice(&'static [&'static str]),
}

struct OptSpec {
    name: &'static str,
    display: &'static str,
    kind: OptKind,
    id: usize,
}

const REPORT_OPTS: &[OptSpec] = &[
    OptSpec {
        name: "--format",
        display: "--format",
        kind: OptKind::Choice(FORMAT_CHOICES),
        id: 0,
    },
    OptSpec {
        name: "--pricing",
        display: "--pricing",
        kind: OptKind::Value,
        id: 1,
    },
    OptSpec {
        name: "--spike-factor",
        display: "--spike-factor",
        kind: OptKind::Float,
        id: 2,
    },
    OptSpec {
        name: "--window-days",
        display: "--window-days",
        kind: OptKind::Int,
        id: 3,
    },
    OptSpec {
        name: "--min-history",
        display: "--min-history",
        kind: OptKind::Int,
        id: 4,
    },
    OptSpec {
        name: "--fail-over",
        display: "--fail-over",
        kind: OptKind::Float,
        id: 5,
    },
    OptSpec {
        name: "-o",
        display: "-o/--output",
        kind: OptKind::Value,
        id: 6,
    },
    OptSpec {
        name: "--output",
        display: "-o/--output",
        kind: OptKind::Value,
        id: 6,
    },
];

const MODELS_OPTS: &[OptSpec] = &[
    OptSpec {
        name: "--pricing",
        display: "--pricing",
        kind: OptKind::Value,
        id: 0,
    },
    OptSpec {
        name: "--format",
        display: "--format",
        kind: OptKind::Choice(FORMAT_CHOICES),
        id: 1,
    },
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum PosMode {
    OneOrMore,
    None,
}

struct SubSpec {
    prog: &'static str,
    usage: &'static str,
    help: &'static str,
    opts: &'static [OptSpec],
    pos: PosMode,
    required_positional: Option<&'static str>,
}

const REPORT_SPEC: SubSpec = SubSpec {
    prog: "llm-cost-calc report",
    usage: REPORT_USAGE,
    help: REPORT_HELP,
    opts: REPORT_OPTS,
    pos: PosMode::OneOrMore,
    required_positional: Some("FILE_OR_DIR"),
};

const MODELS_SPEC: SubSpec = SubSpec {
    prog: "llm-cost-calc models",
    usage: MODELS_USAGE,
    help: MODELS_HELP,
    opts: MODELS_OPTS,
    pos: PosMode::None,
    required_positional: None,
};

const VERSION_SPEC: SubSpec = SubSpec {
    prog: "llm-cost-calc version",
    usage: VERSION_USAGE,
    help: VERSION_HELP,
    opts: &[],
    pos: PosMode::None,
    required_positional: None,
};

fn find_option<'a>(spec: &'a SubSpec, name: &str) -> Option<&'a OptSpec> {
    spec.opts.iter().find(|o| o.name == name)
}

enum SubOutcome<T> {
    Parsed { state: T, extras: Vec<String> },
    Help(&'static str),
    Error(String),
}

fn parse_sub<T>(
    spec: &SubSpec,
    args: &[String],
    mut state: T,
    mut apply: impl FnMut(&mut T, usize, Option<String>) -> Result<(), String>,
    mut positional: impl FnMut(&mut T, String) -> bool,
    positional_ok: impl Fn(&T) -> bool,
) -> SubOutcome<T> {
    let mut extras: Vec<String> = Vec::new();
    let mut after_dd = false;
    let mut i = 0usize;
    while i < args.len() {
        let tok = args[i].as_str();
        if after_dd {
            if !positional(&mut state, tok.to_string()) {
                extras.push(tok.to_string());
            }
            i += 1;
            continue;
        }
        if tok == "--" {
            if spec.pos == PosMode::None {
                extras.extend(args[i..].iter().cloned());
                break;
            }
            after_dd = true;
            i += 1;
            continue;
        }
        if tok == "-h" || tok == "--help" {
            return SubOutcome::Help(spec.help);
        }
        if let Some(rest) = tok.strip_prefix("--help=") {
            return SubOutcome::Error(format!(
                "argument -h/--help: ignored explicit argument {}",
                py_repr_str(rest)
            ));
        }
        if !tok.starts_with("--") && tok.starts_with("-h") && tok.len() > 2 {
            return SubOutcome::Help(spec.help);
        }

        // Resolve the option name and an attached explicit value.
        let mut matched: Option<(&OptSpec, Option<String>)> = None;
        if tok.starts_with("--") {
            let (name, explicit) = match tok.split_once('=') {
                Some((left, right)) => (left, Some(right.to_string())),
                None => (tok, None),
            };
            if let Some(opt) = find_option(spec, name) {
                matched = Some((opt, explicit));
            }
        } else if tok.starts_with('-') && tok.len() > 2 {
            // Short option with attached value: `-ofile` or `-o=file`.
            let name = &tok[..2];
            if let Some(opt) = find_option(spec, name) {
                let rest = &tok[2..];
                let explicit = rest.strip_prefix('=').unwrap_or(rest);
                matched = Some((opt, Some(explicit.to_string())));
            }
        } else if let Some(opt) = find_option(spec, tok) {
            matched = Some((opt, None));
        }

        if let Some((opt, explicit)) = matched {
            let (value, next_i) = match explicit {
                Some(v) => (v, i + 1),
                None => match args.get(i + 1) {
                    Some(next) if !is_option_like(next) => (next.clone(), i + 2),
                    _ => {
                        return SubOutcome::Error(format!(
                            "argument {}: expected one argument",
                            opt.display
                        ));
                    }
                },
            };
            match opt.kind {
                OptKind::Choice(choices) => {
                    if !choices.contains(&value.as_str()) {
                        return SubOutcome::Error(format!(
                            "argument {}: invalid choice: {} (choose from {})",
                            opt.display,
                            py_repr_str(&value),
                            choices.join(", ")
                        ));
                    }
                }
                OptKind::Float => {
                    if parse_py_float(&value).is_none() {
                        return SubOutcome::Error(format!(
                            "argument {}: invalid float value: {}",
                            opt.display,
                            py_repr_str(&value)
                        ));
                    }
                }
                OptKind::Int if py_int_parse(&value).is_none() => {
                    return SubOutcome::Error(format!(
                        "argument {}: invalid int value: {}",
                        opt.display,
                        py_repr_str(&value)
                    ));
                }
                _ => {}
            }
            if let Err(msg) = apply(&mut state, opt.id, Some(value)) {
                return SubOutcome::Error(msg);
            }
            i = next_i;
            continue;
        }
        if is_option_like(tok) {
            extras.push(tok.to_string());
            i += 1;
            continue;
        }
        if !positional(&mut state, tok.to_string()) {
            extras.push(tok.to_string());
        }
        i += 1;
    }
    if let Some(name) = spec.required_positional {
        if !positional_ok(&state) {
            return SubOutcome::Error(format!("the following arguments are required: {name}"));
        }
    }
    SubOutcome::Parsed { state, extras }
}

#[derive(Default)]
struct ReportArgs {
    paths: Vec<String>,
    fmt: String,
    pricing: Option<String>,
    spike_factor: f64,
    window_days: i64,
    min_history: i64,
    fail_over: Option<f64>,
    output: Option<String>,
}

fn default_report_args() -> ReportArgs {
    ReportArgs {
        paths: Vec::new(),
        fmt: "text".to_string(),
        pricing: None,
        spike_factor: 2.0,
        window_days: 7,
        min_history: 2,
        fail_over: None,
        output: None,
    }
}

#[derive(Default)]
struct ModelsArgs {
    pricing: Option<String>,
    fmt: String,
}

fn default_models_args() -> ModelsArgs {
    ModelsArgs {
        pricing: None,
        fmt: "text".to_string(),
    }
}

fn load_pricing(pricing_path: Option<&str>) -> Result<PricingTable, PricingError> {
    match pricing_path {
        None => Ok(builtin_pricing()),
        Some(path) => load_pricing_file(path),
    }
}

fn validate_report_options(args: &ReportArgs) -> Result<(), String> {
    let factor = args.spike_factor;
    if !factor.is_finite() || factor <= 1.0 {
        return Err(format!(
            "--spike-factor must be a finite number greater than 1.0, got {}",
            py_float_repr(factor)
        ));
    }
    if args.window_days < 1 {
        return Err(format!(
            "--window-days must be >= 1, got {}",
            args.window_days
        ));
    }
    if args.min_history < 1 {
        return Err(format!(
            "--min-history must be >= 1, got {}",
            args.min_history
        ));
    }
    if args.min_history > args.window_days {
        return Err(format!(
            "--min-history ({}) cannot be greater than --window-days ({})",
            args.min_history, args.window_days
        ));
    }
    if let Some(fail_over) = args.fail_over {
        if !fail_over.is_finite() || fail_over < 0.0 {
            return Err(format!(
                "--fail-over must be a finite USD amount >= 0, got {}",
                py_float_repr(fail_over)
            ));
        }
    }
    Ok(())
}

fn cmd_report(args: &ReportArgs) -> i32 {
    if let Err(msg) = validate_report_options(args) {
        return report_error(&msg);
    }
    let pricing = match load_pricing(args.pricing.as_deref()) {
        Ok(p) => p,
        Err(exc) => {
            write_stderr(&format!("{TOOL_NAME}: error: {exc}\n"));
            return EXIT_FAIL;
        }
    };
    let usage = match load_usage(&args.paths) {
        Ok(u) => u,
        Err(InputError(msg)) => {
            write_stderr(&format!("{TOOL_NAME}: error: {msg}\n"));
            return EXIT_FAIL;
        }
    };
    let report = build_report(
        &usage.records,
        &pricing,
        &usage.files,
        args.spike_factor,
        args.window_days,
        args.min_history,
    );
    let rendered = match args.fmt.as_str() {
        "json" => render_json(&report),
        "markdown" => render_markdown(&report),
        _ => render_text(&report),
    };
    if let Some(output) = &args.output {
        let target = normalise_path(output);
        if let Err(err) = fs::write(&target, rendered.as_bytes()) {
            write_stderr(&format!(
                "{TOOL_NAME}: error: cannot write {output}: {}\n",
                os_error_message(&err, &target)
            ));
            return EXIT_USAGE;
        }
        write_stderr(&format!("wrote {} report to {output}\n", args.fmt));
    } else {
        write_stdout(&rendered);
    }
    if let Some(fail_over) = args.fail_over {
        if report.total_cost_usd > fail_over {
            write_stderr(&format!(
                "{TOOL_NAME}: error: total cost ${:.4} exceeds --fail-over ${:.4}\n",
                report.total_cost_usd, fail_over
            ));
            return EXIT_FAIL;
        }
    }
    EXIT_OK
}

fn cmd_models(args: &ModelsArgs) -> i32 {
    let pricing = match load_pricing(args.pricing.as_deref()) {
        Ok(p) => p,
        Err(exc) => {
            write_stderr(&format!("{TOOL_NAME}: error: {exc}\n"));
            return EXIT_FAIL;
        }
    };
    let rendered = match args.fmt.as_str() {
        "json" => render_models_json(&pricing),
        "markdown" => render_models_markdown(&pricing),
        _ => render_models_text(&pricing),
    };
    write_stdout(&rendered);
    EXIT_OK
}

fn finish<T>(outcome: SubOutcome<T>, spec: &SubSpec, top_extras: Vec<String>) -> Result<T, i32> {
    match outcome {
        SubOutcome::Help(text) => {
            write_stdout(text);
            Err(EXIT_OK)
        }
        SubOutcome::Error(msg) => Err(sub_error(spec.usage, spec.prog, &msg)),
        SubOutcome::Parsed { state, extras } => {
            let mut all_extras = top_extras;
            all_extras.extend(extras);
            if !all_extras.is_empty() {
                return Err(top_error(&format!(
                    "unrecognized arguments: {}",
                    all_extras.join(" ")
                )));
            }
            Ok(state)
        }
    }
}

pub fn run(args: &[String]) -> i32 {
    let mut top_extras: Vec<String> = Vec::new();
    let mut command: Option<String> = None;
    let mut sub_args: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let tok = args[i].as_str();
        if tok == "--" {
            if i + 1 < args.len() {
                command = Some(args[i + 1].clone());
                sub_args = args[i + 2..].to_vec();
            }
            break;
        }
        if tok == "-h" || tok == "--help" {
            write_stdout(TOP_HELP);
            return EXIT_OK;
        }
        if let Some(rest) = tok.strip_prefix("--help=") {
            return top_error(&format!(
                "argument -h/--help: ignored explicit argument {}",
                py_repr_str(rest)
            ));
        }
        if !tok.starts_with("--") && tok.starts_with("-h") && tok.len() > 2 {
            write_stdout(TOP_HELP);
            return EXIT_OK;
        }
        if tok == "--version" {
            write_stdout(&format!("{TOOL_NAME} {VERSION}\n"));
            return EXIT_OK;
        }
        if let Some(rest) = tok.strip_prefix("--version=") {
            return top_error(&format!(
                "argument --version: ignored explicit argument {}",
                py_repr_str(rest)
            ));
        }
        if is_option_like(tok) {
            top_extras.push(tok.to_string());
            i += 1;
            continue;
        }
        command = Some(tok.to_string());
        sub_args = args[i + 1..].to_vec();
        break;
    }

    let Some(command) = command else {
        return top_error("the following arguments are required: COMMAND");
    };
    if !COMMAND_CHOICES.contains(&command.as_str()) {
        return top_error(&format!(
            "argument COMMAND: invalid choice: {} (choose from report, models, version)",
            py_repr_str(&command)
        ));
    }

    match command.as_str() {
        "report" => {
            let outcome = parse_sub::<ReportArgs>(
                &REPORT_SPEC,
                &sub_args,
                default_report_args(),
                |state, id, value| {
                    match id {
                        0 => state.fmt = value.unwrap_or_default(),
                        1 => state.pricing = value,
                        2 => {
                            state.spike_factor =
                                parse_py_float(&value.unwrap_or_default()).unwrap_or(f64::NAN)
                        }
                        3 => {
                            state.window_days =
                                py_int_parse(&value.unwrap_or_default()).unwrap_or(0)
                        }
                        4 => {
                            state.min_history =
                                py_int_parse(&value.unwrap_or_default()).unwrap_or(0)
                        }
                        5 => state.fail_over = parse_py_float(&value.unwrap_or_default()),
                        6 => state.output = value,
                        _ => {}
                    }
                    Ok(())
                },
                |state, tok| {
                    state.paths.push(tok);
                    true
                },
                |state: &ReportArgs| !state.paths.is_empty(),
            );
            match finish(outcome, &REPORT_SPEC, top_extras) {
                Ok(state) => cmd_report(&state),
                Err(code) => code,
            }
        }
        "models" => {
            let outcome = parse_sub::<ModelsArgs>(
                &MODELS_SPEC,
                &sub_args,
                default_models_args(),
                |state, id, value| {
                    match id {
                        0 => state.pricing = value,
                        1 => state.fmt = value.unwrap_or_default(),
                        _ => {}
                    }
                    Ok(())
                },
                |_, _| false,
                |_| true,
            );
            match finish(outcome, &MODELS_SPEC, top_extras) {
                Ok(state) => cmd_models(&state),
                Err(code) => code,
            }
        }
        _ => {
            let outcome = parse_sub::<()>(
                &VERSION_SPEC,
                &sub_args,
                (),
                |_, _, _| Ok(()),
                |_, _| false,
                |_| true,
            );
            match finish(outcome, &VERSION_SPEC, top_extras) {
                Ok(()) => {
                    write_stdout(&format!("{TOOL_NAME} {VERSION}\n"));
                    EXIT_OK
                }
                Err(code) => code,
            }
        }
    }
}
