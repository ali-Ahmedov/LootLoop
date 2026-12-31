use std::process::ExitCode;

use lootloop_api::{
    EvalContext, ProjectV2, SweepSpec, curves_map, exact_source_success_probability, merged_inputs,
    parse_project_v2, percentile, project_entity_instances,
    run_scenario_cancellable_partial_with_entities, run_scenario_with_entities,
    run_sweep_with_entities, sample_mean,
};
use lootloop_core::{FormulaValue, SeededRng};

const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 2;
const EXIT_IO: u8 = 3;
const EXIT_VALIDATION: u8 = 4;
const EXIT_RUNTIME: u8 = 5;
const EXIT_UNSUPPORTED: u8 = 6;
const EXIT_ASSERT_FAILED: u8 = 7;
const EXIT_CANCELLED: u8 = 8;

static CANCEL_FLAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
extern "system" fn ctrl_c_handler(kind: u32) -> i32 {
    if kind == 0 {
        CANCEL_FLAG.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    1
}

#[cfg(windows)]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
}

fn install_cancel_handler() {
    #[cfg(windows)]
    unsafe {
        SetConsoleCtrlHandler(Some(ctrl_c_handler), 1);
    }
}

fn exit_for_core(error: &lootloop_core::CoreError) -> u8 {
    match error {
        lootloop_core::CoreError::Validation(_) => EXIT_VALIDATION,
        lootloop_core::CoreError::Unsupported(_) => EXIT_UNSUPPORTED,
        lootloop_core::CoreError::Cancelled => EXIT_CANCELLED,
        lootloop_core::CoreError::Internal(_) => EXIT_RUNTIME,
    }
}

fn map_core(error: lootloop_core::CoreError) -> (u8, String) {
    let code = exit_for_core(&error);
    (code, error.to_string())
}
const DEFAULT_SEED: u64 = 42;

const USAGE: &str = "usage:\n  lootloop-cli run <project.v2.json> [--scenario ID] [--seed N] [--runs N] [--out FILE]\n  lootloop-cli report <project.v2.json> [--scenario ID] [--seed N] [--runs N] [--out FILE]\n  lootloop-cli exact <project.v2.json> [--scenario ID] [--item ITEM_ID] [--expected | --attempts]\n  lootloop-cli sweep <project.v2.json> --var NAME --values V1,V2,... [--scenario ID] [--seed N] [--out FILE]\n  lootloop-cli solve <project.v2.json> --var NAME --track NAME --lo A --hi B --target T [--stat percentile|mean] [--percentile P] [--tol T] [--evals N] [--scenario ID] [--seed N] [--out FILE]\n  lootloop-cli pareto <project.v2.json> --var1 NAME --values1 V1,V2,... --var2 NAME --values2 V1,V2,... --track1 NAME --track2 NAME [--scenario ID] [--seed N] [--out FILE]\n  lootloop-cli assert <project.v2.json> [--scenario ID] [--seed N] [--stat percentile|mean] [--percentile P] [--op at-least|at-most|near --expected X] [--tolerance T] [--out FILE] (without --op/--expected, runs the project's bundled assertions)\n  lootloop-cli compare <a.v2.json> <b.v2.json> [--scenario ID] [--seed N] [--out FILE]\n  lootloop-cli validate <project.v2.json>\n  lootloop-cli classify <project.v2.json>\n  lootloop-cli explain <project.v2.json> --var NAME [--scenario ID]\n  lootloop-cli migrate <project.v1.json> [--out FILE]\n  lootloop-cli schema\n  lootloop-cli agent-catalog\n  lootloop-cli --version\n  lootloop-cli --help\n  (any command may add --json-errors for machine-readable errors)";

const SCHEMA_V2: &str = include_str!("../assets/schema-v2.json");

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Version,
    Run {
        path: String,
        scenario: Option<String>,
        seed: u64,
        runs: u64,
        out: Option<String>,
    },
    Exact {
        path: String,
        scenario: Option<String>,
        item: Option<String>,
        expected: bool,
        attempts: bool,
    },
    Validate {
        path: String,
    },
    Classify {
        path: String,
    },
    AgentCatalog,
    Explain {
        path: String,
        scenario: Option<String>,
        variable: String,
    },
    Schema,
    Migrate {
        path: String,
        out: Option<String>,
    },
    Sweep {
        path: String,
        scenario: Option<String>,
        variable: String,
        values: Vec<f64>,
        seed: u64,
        out: Option<String>,
    },
    Solve {
        path: String,
        scenario: Option<String>,
        variable: String,
        track: String,
        lo: f64,
        hi: f64,
        target: f64,
        stat: AssertStat,
        percentile: f64,
        seed: u64,
        tolerance: f64,
        evals: usize,
        out: Option<String>,
    },
    Pareto {
        path: String,
        scenario: Option<String>,
        variable1: String,
        values1: Vec<f64>,
        variable2: String,
        values2: Vec<f64>,
        track1: String,
        track2: String,
        minimize1: bool,
        minimize2: bool,
        max_obj2: Option<f64>,
        seed: u64,
        out: Option<String>,
    },
    Report {
        path: String,
        scenario: Option<String>,
        seed: u64,
        runs: u64,
        out: Option<String>,
    },
    Assert {
        path: String,
        scenario: Option<String>,
        seed: u64,
        stat: AssertStat,
        percentile: f64,
        op: Option<lootloop_api::Comparison>,
        expected: Option<f64>,
        tolerance: f64,
        out: Option<String>,
    },
    Compare {
        path_a: String,
        path_b: String,
        scenario: Option<String>,
        seed: u64,
        out: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum AssertStat {
    Percentile,
    Mean,
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    match first.as_str() {
        "--help" | "-h" | "help" => {
            if args.len() != 1 {
                return Err("--help takes no arguments".to_string());
            }
            return Ok(Command::Help);
        }
        "--version" | "-V" | "version" => {
            if args.len() != 1 {
                return Err("--version takes no arguments".to_string());
            }
            return Ok(Command::Version);
        }
        "agent-catalog" => {
            if args.len() != 1 {
                return Err("agent-catalog takes no arguments".to_string());
            }
            return Ok(Command::AgentCatalog);
        }
        "schema" => {
            if args.len() != 1 {
                return Err("schema takes no arguments".to_string());
            }
            return Ok(Command::Schema);
        }
        "run" | "exact" | "validate" | "sweep" | "migrate" | "report" | "assert" | "compare"
        | "solve" | "classify" | "pareto" | "explain" => {}
        other => return Err(format!("unknown command {other}")),
    }
    let Some(path) = args.get(1) else {
        return Err(format!("missing project file for {}", first));
    };
    if first == "validate" {
        if args.len() != 2 {
            return Err("validate takes only a project file".to_string());
        }
        return Ok(Command::Validate { path: path.clone() });
    }
    if first == "classify" {
        if args.len() != 2 {
            return Err("classify takes only a project file".to_string());
        }
        return Ok(Command::Classify { path: path.clone() });
    }
    if first == "migrate" {
        let mut out: Option<String> = None;
        let mut i = 2;
        while i < args.len() {
            match args[i].as_str() {
                "--out" => {
                    let Some(value) = args.get(i + 1) else {
                        return Err("--out requires a value".to_string());
                    };
                    if out.is_some() {
                        return Err("--out given twice".to_string());
                    }
                    out = Some(value.clone());
                    i += 2;
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        return Ok(Command::Migrate {
            path: path.clone(),
            out,
        });
    }
    if first == "compare" {
        let Some(path_b) = args.get(2) else {
            return Err("compare requires two project files".to_string());
        };
        let mut scenario: Option<String> = None;
        let mut seed = DEFAULT_SEED;
        let mut seed_given = false;
        let mut out: Option<String> = None;
        let mut i = 3;
        while i < args.len() {
            match args[i].as_str() {
                "--scenario" => {
                    let Some(value) = args.get(i + 1) else {
                        return Err("--scenario requires a value".to_string());
                    };
                    if scenario.is_some() {
                        return Err("--scenario given twice".to_string());
                    }
                    scenario = Some(value.clone());
                    i += 2;
                }
                "--seed" => {
                    let Some(value) = args.get(i + 1) else {
                        return Err("--seed requires a value".to_string());
                    };
                    if seed_given {
                        return Err("--seed given twice".to_string());
                    }
                    seed_given = true;
                    seed = value
                        .parse::<u64>()
                        .map_err(|_| format!("invalid seed {value}"))?;
                    i += 2;
                }
                "--out" => {
                    let Some(value) = args.get(i + 1) else {
                        return Err("--out requires a value".to_string());
                    };
                    if out.is_some() {
                        return Err("--out given twice".to_string());
                    }
                    out = Some(value.clone());
                    i += 2;
                }
                other => return Err(format!("unknown argument {other}")),
            }
        }
        return Ok(Command::Compare {
            path_a: path.clone(),
            path_b: path_b.clone(),
            scenario,
            seed,
            out,
        });
    }
    let mut scenario = None;
    let mut seed = DEFAULT_SEED;
    let mut item: Option<String> = None;
    let mut expected = false;
    let mut attempts = false;
    let mut out_file: Option<String> = None;
    let mut runs: u64 = 1;
    let mut runs_given = false;
    let mut seed_given = false;
    let mut sweep_variable: Option<String> = None;
    let mut sweep_values: Option<Vec<f64>> = None;
    let mut assert_stat: Option<AssertStat> = None;
    let mut assert_percentile: Option<f64> = None;
    let mut assert_op: Option<String> = None;
    let mut assert_expected: Option<f64> = None;
    let mut assert_tolerance: Option<f64> = None;
    let mut solve_track: Option<String> = None;
    let mut solve_lo: Option<f64> = None;
    let mut solve_hi: Option<f64> = None;
    let mut solve_target: Option<f64> = None;
    let mut solve_tolerance: Option<f64> = None;
    let mut solve_evals: Option<usize> = None;
    let mut pareto_var1: Option<String> = None;
    let mut pareto_var2: Option<String> = None;
    let mut pareto_values1: Option<Vec<f64>> = None;
    let mut pareto_values2: Option<Vec<f64>> = None;
    let mut pareto_track1: Option<String> = None;
    let mut pareto_track2: Option<String> = None;
    let mut pareto_max_obj2: Option<f64> = None;
    let mut pareto_min1 = false;
    let mut pareto_min2 = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--scenario" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--scenario requires a value".to_string());
                };
                if scenario.is_some() {
                    return Err("--scenario given twice".to_string());
                }
                scenario = Some(value.clone());
                i += 2;
            }
            "--item" if first == "exact" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--item requires a value".to_string());
                };
                if item.is_some() {
                    return Err("--item given twice".to_string());
                }
                item = Some(value.clone());
                i += 2;
            }
            "--expected" if first == "exact" => {
                expected = true;
                i += 1;
            }
            "--attempts" if first == "exact" => {
                attempts = true;
                i += 1;
            }
            "--runs" if first == "run" || first == "report" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--runs requires a value".to_string());
                };
                let parsed: u64 = value
                    .parse()
                    .map_err(|_| format!("invalid --runs value {value}"))?;
                if parsed == 0 || parsed > 100_000 {
                    return Err("--runs must be between 1 and 100000".to_string());
                }
                if runs_given {
                    return Err("--runs given twice".to_string());
                }
                runs_given = true;
                runs = parsed;
                i += 2;
            }
            "--out"
                if first == "run"
                    || first == "report"
                    || first == "sweep"
                    || first == "assert"
                    || first == "solve"
                    || first == "pareto" =>
            {
                let Some(value) = args.get(i + 1) else {
                    return Err("--out requires a value".to_string());
                };
                if out_file.is_some() {
                    return Err("--out given twice".to_string());
                }
                out_file = Some(value.clone());
                i += 2;
            }
            "--var1" | "--var2" | "--track1" | "--track2" if first == "pareto" => {
                let flag = args[i].clone();
                let Some(value) = args.get(i + 1) else {
                    return Err(format!("{flag} requires a value"));
                };
                let slot = match flag.as_str() {
                    "--var1" => &mut pareto_var1,
                    "--var2" => &mut pareto_var2,
                    "--track1" => &mut pareto_track1,
                    _ => &mut pareto_track2,
                };
                if slot.is_some() {
                    return Err(format!("{flag} given twice"));
                }
                *slot = Some(value.clone());
                i += 2;
            }
            "--values1" | "--values2" if first == "pareto" => {
                let flag = args[i].clone();
                let Some(value) = args.get(i + 1) else {
                    return Err(format!("{flag} requires a value"));
                };
                let mut parsed = Vec::new();
                for part in value.split(',') {
                    let number: f64 = part
                        .trim()
                        .parse()
                        .map_err(|_| format!("invalid {flag} value {part}"))?;
                    if !number.is_finite() {
                        return Err(format!("invalid {flag} value {part}"));
                    }
                    parsed.push(number);
                }
                if parsed.is_empty() {
                    return Err(format!("{flag} must list at least one value"));
                }
                let slot = if flag == "--values1" {
                    &mut pareto_values1
                } else {
                    &mut pareto_values2
                };
                if slot.is_some() {
                    return Err(format!("{flag} given twice"));
                }
                *slot = Some(parsed);
                i += 2;
            }
            "--min1" if first == "pareto" => {
                if pareto_min1 {
                    return Err("--min1 given twice".to_string());
                }
                pareto_min1 = true;
                i += 1;
            }
            "--min2" if first == "pareto" => {
                if pareto_min2 {
                    return Err("--min2 given twice".to_string());
                }
                pareto_min2 = true;
                i += 1;
            }
            "--max-obj2" if first == "pareto" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--max-obj2 requires a value".to_string());
                };
                if pareto_max_obj2.is_some() {
                    return Err("--max-obj2 given twice".to_string());
                }
                let parsed: f64 = value
                    .parse()
                    .map_err(|_| format!("invalid --max-obj2 value {value}"))?;
                if !parsed.is_finite() {
                    return Err(format!("invalid --max-obj2 value {value}"));
                }
                pareto_max_obj2 = Some(parsed);
                i += 2;
            }
            "--track" if first == "solve" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--track requires a value".to_string());
                };
                if solve_track.is_some() {
                    return Err("--track given twice".to_string());
                }
                solve_track = Some(value.clone());
                i += 2;
            }
            "--lo" | "--hi" | "--target" | "--tol" if first == "solve" => {
                let flag = args[i].clone();
                let Some(value) = args.get(i + 1) else {
                    return Err(format!("{flag} requires a value"));
                };
                let parsed: f64 = value
                    .parse()
                    .map_err(|_| format!("invalid {flag} value {value}"))?;
                if !parsed.is_finite() {
                    return Err(format!("invalid {flag} value {value}"));
                }
                let slot = match flag.as_str() {
                    "--lo" => &mut solve_lo,
                    "--hi" => &mut solve_hi,
                    "--target" => &mut solve_target,
                    _ => &mut solve_tolerance,
                };
                if slot.is_some() {
                    return Err(format!("{flag} given twice"));
                }
                *slot = Some(parsed);
                i += 2;
            }
            "--evals" if first == "solve" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--evals requires a value".to_string());
                };
                if solve_evals.is_some() {
                    return Err("--evals given twice".to_string());
                }
                solve_evals = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --evals value {value}"))?,
                );
                i += 2;
            }
            "--var" if first == "sweep" || first == "solve" || first == "explain" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--var requires a value".to_string());
                };
                if sweep_variable.is_some() {
                    return Err("--var given twice".to_string());
                }
                sweep_variable = Some(value.clone());
                i += 2;
            }
            "--values" if first == "sweep" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--values requires a value".to_string());
                };
                let mut parsed = Vec::new();
                for part in value.split(',') {
                    let number: f64 = part
                        .trim()
                        .parse()
                        .map_err(|_| format!("invalid sweep value {part}"))?;
                    if !number.is_finite() {
                        return Err(format!("invalid sweep value {part}"));
                    }
                    parsed.push(number);
                }
                if parsed.is_empty() {
                    return Err("--values must list at least one value".to_string());
                }
                if sweep_values.is_some() {
                    return Err("--values given twice".to_string());
                }
                sweep_values = Some(parsed);
                i += 2;
            }
            "--stat" if first == "assert" || first == "solve" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--stat requires a value".to_string());
                };
                if assert_stat.is_some() {
                    return Err("--stat given twice".to_string());
                }
                assert_stat = Some(match value.as_str() {
                    "percentile" => AssertStat::Percentile,
                    "mean" => AssertStat::Mean,
                    other => return Err(format!("invalid --stat {other}")),
                });
                i += 2;
            }
            "--percentile" if first == "assert" || first == "solve" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--percentile requires a value".to_string());
                };
                if assert_percentile.is_some() {
                    return Err("--percentile given twice".to_string());
                }
                let parsed: f64 = value
                    .parse()
                    .map_err(|_| format!("invalid --percentile value {value}"))?;
                if !parsed.is_finite() || !(0.0..=100.0).contains(&parsed) {
                    return Err("--percentile must be between 0 and 100".to_string());
                }
                assert_percentile = Some(parsed);
                i += 2;
            }
            "--op" if first == "assert" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--op requires a value".to_string());
                };
                if assert_op.is_some() {
                    return Err("--op given twice".to_string());
                }
                assert_op = Some(value.clone());
                i += 2;
            }
            "--expected" if first == "assert" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--expected requires a value".to_string());
                };
                if assert_expected.is_some() {
                    return Err("--expected given twice".to_string());
                }
                let parsed: f64 = value
                    .parse()
                    .map_err(|_| format!("invalid --expected value {value}"))?;
                if !parsed.is_finite() {
                    return Err("--expected must be finite".to_string());
                }
                assert_expected = Some(parsed);
                i += 2;
            }
            "--tolerance" if first == "assert" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--tolerance requires a value".to_string());
                };
                if assert_tolerance.is_some() {
                    return Err("--tolerance given twice".to_string());
                }
                let parsed: f64 = value
                    .parse()
                    .map_err(|_| format!("invalid --tolerance value {value}"))?;
                if !parsed.is_finite() || parsed < 0.0 {
                    return Err("--tolerance must be non-negative".to_string());
                }
                assert_tolerance = Some(parsed);
                i += 2;
            }
            "--seed"
                if first == "run"
                    || first == "sweep"
                    || first == "report"
                    || first == "assert"
                    || first == "solve"
                    || first == "pareto" =>
            {
                let Some(value) = args.get(i + 1) else {
                    return Err("--seed requires a value".to_string());
                };
                if seed_given {
                    return Err("--seed given twice".to_string());
                }
                seed_given = true;
                seed = value
                    .parse::<u64>()
                    .map_err(|_| format!("invalid seed {value}"))?;
                i += 2;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if first == "assert" {
        let op = match (&assert_op, &assert_expected) {
            (None, None) => None,
            (Some(op_raw), Some(_)) => Some(match op_raw.as_str() {
                "at-least" => lootloop_api::Comparison::AtLeast,
                "at-most" => lootloop_api::Comparison::AtMost,
                "near" => lootloop_api::Comparison::Near,
                other => return Err(format!("invalid --op {other}")),
            }),
            _ => {
                return Err(
                    "assert requires both --op and --expected, or neither to run preset assertions"
                        .to_string(),
                );
            }
        };
        return Ok(Command::Assert {
            path: path.clone(),
            scenario,
            seed,
            stat: assert_stat.unwrap_or(AssertStat::Percentile),
            percentile: assert_percentile.unwrap_or(50.0),
            op,
            expected: assert_expected,
            tolerance: assert_tolerance.unwrap_or(0.0),
            out: out_file,
        });
    }
    if first == "explain" {
        let Some(variable) = sweep_variable else {
            return Err("explain requires --var NAME".to_string());
        };
        return Ok(Command::Explain {
            path: path.clone(),
            scenario,
            variable,
        });
    }
    if first == "pareto" {
        let (
            Some(variable1),
            Some(values1),
            Some(variable2),
            Some(values2),
            Some(track1),
            Some(track2),
        ) = (
            pareto_var1,
            pareto_values1,
            pareto_var2,
            pareto_values2,
            pareto_track1,
            pareto_track2,
        )
        else {
            return Err(
                "pareto requires --var1/--values1 and --var2/--values2 and --track1/--track2"
                    .to_string(),
            );
        };
        return Ok(Command::Pareto {
            path: path.clone(),
            scenario,
            variable1,
            values1,
            variable2,
            values2,
            track1,
            track2,
            minimize1: pareto_min1,
            minimize2: pareto_min2,
            max_obj2: pareto_max_obj2,
            seed,
            out: out_file,
        });
    }
    if first == "solve" {
        let (Some(variable), Some(track), Some(lo), Some(hi), Some(target)) = (
            sweep_variable,
            solve_track,
            solve_lo,
            solve_hi,
            solve_target,
        ) else {
            return Err(
                "solve requires --var NAME --track NAME --lo A --hi B --target T".to_string(),
            );
        };
        return Ok(Command::Solve {
            path: path.clone(),
            scenario,
            variable,
            track,
            lo,
            hi,
            target,
            stat: assert_stat.unwrap_or(AssertStat::Mean),
            percentile: assert_percentile.unwrap_or(50.0),
            seed,
            tolerance: solve_tolerance.unwrap_or(0.0),
            evals: solve_evals.unwrap_or(24),
            out: out_file,
        });
    }
    if first == "sweep" {
        let (Some(variable), Some(values)) = (sweep_variable, sweep_values) else {
            return Err("sweep requires --var NAME and --values V1,V2,...".to_string());
        };
        return Ok(Command::Sweep {
            path: path.clone(),
            scenario,
            variable,
            values,
            seed,
            out: out_file,
        });
    }
    if first == "report" {
        return Ok(Command::Report {
            path: path.clone(),
            scenario,
            seed,
            runs,
            out: out_file,
        });
    }
    if first == "run" {
        Ok(Command::Run {
            path: path.clone(),
            scenario,
            seed,
            runs,
            out: out_file,
        })
    } else {
        if expected && attempts {
            return Err("--expected and --attempts are mutually exclusive".to_string());
        }
        if attempts && item.is_some() {
            return Err("--attempts cannot be combined with --item".to_string());
        }
        Ok(Command::Exact {
            path: path.clone(),
            scenario,
            item,
            expected,
            attempts,
        })
    }
}

fn load_project(path: &str) -> Result<ProjectV2, (u8, String)> {
    let text =
        std::fs::read_to_string(path).map_err(|e| (EXIT_IO, format!("cannot read {path}: {e}")))?;
    parse_project_v2(&text).map_err(|e| (EXIT_VALIDATION, e.to_string()))
}

fn select_scenario<'a>(
    project: &'a ProjectV2,
    scenario_id: &Option<String>,
) -> Result<&'a lootloop_api::ScenarioDef, (u8, String)> {
    match scenario_id {
        Some(id) => project
            .scenarios
            .iter()
            .find(|s| &s.id == id)
            .ok_or_else(|| (EXIT_VALIDATION, format!("unknown scenario {id}"))),
        None => project
            .scenarios
            .first()
            .ok_or_else(|| (EXIT_VALIDATION, "project has no scenarios".to_string())),
    }
}

fn emit(out: &Option<String>, json: String) -> Result<String, (u8, String)> {
    match out {
        Some(out_path) => {
            std::fs::write(out_path, &json)
                .map_err(|e| (EXIT_IO, format!("cannot write {out_path}: {e}")))?;
            Ok(serde_json::json!({
                "ok": true,
                "written": out_path,
            })
            .to_string())
        }
        None => Ok(json),
    }
}

fn run_command(
    path: &str,
    scenario_id: &Option<String>,
    seed: u64,
    runs: u64,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    if runs > 1 {
        let mut report = lootloop_api::scenario_report_multi_cancellable(
            &project,
            &scenario,
            seed,
            runs,
            &CANCEL_FLAG,
        )
        .map_err(map_core)?;
        if let Some(object) = report.as_object_mut() {
            object.insert("ok".to_string(), serde_json::json!(true));
            object.insert("command".to_string(), serde_json::json!("run"));
        }
        return emit(out, report.to_string());
    }
    let mut rng = SeededRng::new(seed);
    let result = run_scenario_cancellable_partial_with_entities(
        &project.sources,
        &scenario,
        &project.variables,
        &project.profiles,
        curves,
        &mut rng,
        &CANCEL_FLAG,
        project_entity_instances(&project),
    )
    .map_err(map_core)?;
    let cancelled = result.stopped_by.as_deref() == Some("cancelled");
    let samples_json = if result.samples.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::json!({
            "count": result.samples.len(),
            "mean": sample_mean(&result.samples),
            "p50": percentile(&result.samples, 50.0),
            "p90": percentile(&result.samples, 90.0),
        })
    };
    let final_state: serde_json::Map<String, serde_json::Value> = result
        .final_state
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                serde_json::to_value(v).unwrap_or(serde_json::Value::Null),
            )
        })
        .collect();
    let mut payload = serde_json::json!({
        "ok": !cancelled,
        "cancelled": cancelled,
        "command": "run",
        "scenario": scenario.id,
        "seed": seed,
        "attempts_done": result.attempts_done,
        "stopped_by": result.stopped_by,
        "grants_total": result.grants_total,
        "inventory": result.inventory,
        "final_state": final_state,
        "samples": samples_json,
    });
    if !result.samples_multi.is_empty() {
        let mut multi = serde_json::Map::new();
        for (name, series) in &result.samples_multi {
            multi.insert(
                name.clone(),
                serde_json::json!({
                    "count": series.len(),
                    "mean": sample_mean(series),
                    "p50": percentile(series, 50.0),
                    "p90": percentile(series, 90.0),
                }),
            );
        }
        payload["samples_multi"] = serde_json::Value::Object(multi);
    }
    if scenario.track_events {
        payload["trace"] = serde_json::json!(
            result
                .trace
                .iter()
                .map(|entry| {
                    let mut grants: std::collections::BTreeMap<&String, f64> =
                        std::collections::BTreeMap::new();
                    for (item, qty) in &entry.grants {
                        *grants.entry(item).or_insert(0.0) += qty;
                    }
                    serde_json::json!({
                        "attempt": entry.attempt,
                        "source_id": entry.source_id,
                        "success": entry.success,
                        "skipped": entry.skipped,
                        "grants": grants,
                    })
                })
                .collect::<Vec<_>>()
        );
    }
    let json = payload.to_string();
    if cancelled {
        return match emit(out, json.clone()) {
            Ok(_) => Err((EXIT_CANCELLED, json)),
            Err(error) => Err(error),
        };
    }
    emit(out, json)
}

fn exact_command(
    path: &str,
    scenario_id: &Option<String>,
    item: &Option<String>,
    expected: bool,
    attempts: bool,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let inputs = merged_inputs(&scenario, &project.profiles)
        .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let ctx = EvalContext::new(project.variables.clone(), inputs, curves);
    if let Some(item_id) = item {
        let probability = if expected {
            lootloop_api::exact_table_expected_quantity(
                &project.sources,
                &scenario.source_id,
                item_id,
                &project.variables,
                &ctx,
            )
        } else {
            lootloop_api::exact_table_item_probability(
                &project.sources,
                &scenario.source_id,
                item_id,
                &project.variables,
                &ctx,
            )
        }
        .map_err(|e| match e {
            lootloop_core::CoreError::Unsupported(m) => (EXIT_UNSUPPORTED, m),
            other => (exit_for_core(&other), other.to_string()),
        })?;
        let mut out = serde_json::json!({
            "ok": true,
            "command": "exact",
            "scenario": scenario.id,
            "source": scenario.source_id,
            "item": item_id,
        });
        if expected {
            out["exact_expected_quantity"] = serde_json::json!(probability);
        } else {
            out["exact_item_probability"] = serde_json::json!(probability);
        }
        return Ok(out.to_string());
    }
    if attempts {
        let value = lootloop_api::exact_expected_attempts_chance(
            &project.sources,
            &scenario.source_id,
            &project.variables,
            &ctx,
        )
        .map_err(|e| match e {
            lootloop_core::CoreError::Unsupported(m) => (EXIT_UNSUPPORTED, m),
            other => (exit_for_core(&other), other.to_string()),
        })?;
        return Ok(serde_json::json!({
            "ok": true,
            "command": "exact",
            "scenario": scenario.id,
            "source": scenario.source_id,
            "exact_expected_attempts": value,
        })
        .to_string());
    }
    if expected {
        let value = lootloop_api::exact_expected_roll_value(
            &project.sources,
            &scenario.source_id,
            &project.variables,
            &ctx,
        )
        .map_err(|e| match e {
            lootloop_core::CoreError::Unsupported(m) => (EXIT_UNSUPPORTED, m),
            other => (exit_for_core(&other), other.to_string()),
        })?;
        return Ok(serde_json::json!({
            "ok": true,
            "command": "exact",
            "scenario": scenario.id,
            "source": scenario.source_id,
            "exact_expected_roll_value": value,
        })
        .to_string());
    }
    let probability = exact_source_success_probability(
        &project.sources,
        &scenario.source_id,
        &project.variables,
        &ctx,
    )
    .map_err(|e| match e {
        lootloop_core::CoreError::Unsupported(m) => (EXIT_UNSUPPORTED, m),
        other => (exit_for_core(&other), other.to_string()),
    })?;
    Ok(serde_json::json!({
        "ok": true,
        "command": "exact",
        "scenario": scenario.id,
        "source": scenario.source_id,
        "exact_success_probability": probability,
    })
    .to_string())
}

#[allow(clippy::too_many_arguments)]
fn pareto_command(
    path: &str,
    scenario_id: &Option<String>,
    variable1: &str,
    values1: &[f64],
    variable2: &str,
    values2: &[f64],
    track1: &str,
    track2: &str,
    minimize1: bool,
    minimize2: bool,
    max_obj2: Option<f64>,
    seed: u64,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let result = lootloop_api::pareto_frontier(
        &project, &scenario, variable1, values1, variable2, values2, track1, track2, minimize1,
        minimize2, max_obj2, seed,
    )
    .map_err(map_core)?;
    emit(out, result.to_string())
}

#[allow(clippy::too_many_arguments)]
fn solve_command(
    path: &str,
    scenario_id: &Option<String>,
    variable: &str,
    track: &str,
    lo: f64,
    hi: f64,
    target: f64,
    stat: AssertStat,
    percentile: f64,
    seed: u64,
    tolerance: f64,
    evals: usize,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let use_percentile = match stat {
        AssertStat::Percentile => Some(percentile),
        AssertStat::Mean => None,
    };
    let result = lootloop_api::solve_for_target(
        &project,
        &scenario,
        variable,
        track,
        lo,
        hi,
        target,
        use_percentile,
        seed,
        tolerance,
        evals,
    )
    .map_err(map_core)?;
    emit(out, result.to_string())
}

fn sweep_command(
    path: &str,
    scenario_id: &Option<String>,
    variable: &str,
    values: &[f64],
    seed: u64,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let spec = SweepSpec {
        variable: variable.to_string(),
        values: values.iter().map(|v| FormulaValue::Num(*v)).collect(),
        base_seed: seed,
    };
    let rows = run_sweep_with_entities(
        &project.sources,
        &scenario,
        &project.variables,
        &project.profiles,
        curves,
        &spec,
        project_entity_instances(&project),
    )
    .map_err(map_core)?;
    let row_json: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "value": row.value,
                "attempts_done": row.attempts_done,
                "mean_sample": row.mean_sample,
                "p50_sample": row.p50_sample,
                "p90_sample": row.p90_sample,
            })
        })
        .collect();
    emit(
        out,
        serde_json::json!({
            "ok": true,
            "command": "sweep",
            "scenario": scenario.id,
            "variable": variable,
            "seed": seed,
            "rows": row_json,
        })
        .to_string(),
    )
}

fn report_command(
    path: &str,
    scenario_id: &Option<String>,
    seed: u64,
    runs: u64,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let report = if runs > 1 {
        lootloop_api::scenario_report_multi(&project, &scenario, seed, runs)
    } else {
        lootloop_api::scenario_report(&project, &scenario, seed)
    }
    .map_err(map_core)?;
    let json = serde_json::to_string(&report).map_err(|e| (EXIT_RUNTIME, e.to_string()))?;
    emit(out, json)
}

fn migrate_command(path: &str, out: &Option<String>) -> Result<String, (u8, String)> {
    let text =
        std::fs::read_to_string(path).map_err(|e| (EXIT_IO, format!("cannot read {path}: {e}")))?;
    let (project, warnings) = lootloop_api::migrate_v1_json_with_report(&text)
        .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let value = serde_json::json!({
        "schema_version": 2,
        "project": serde_json::to_value(&project)
            .map_err(|e| (EXIT_RUNTIME, e.to_string()))?,
        "warnings": warnings,
    });
    let pretty = serde_json::to_string_pretty(&value).map_err(|e| (EXIT_RUNTIME, e.to_string()))?;
    if let Some(out_path) = out {
        std::fs::write(out_path, &pretty)
            .map_err(|e| (EXIT_IO, format!("cannot write {out_path}: {e}")))?;
        return Ok(serde_json::json!({
            "ok": true,
            "command": "migrate",
            "written": out_path,
        })
        .to_string());
    }
    Ok(pretty)
}

struct AssertParams {
    stat: AssertStat,
    percentile: f64,
    op: Option<lootloop_api::Comparison>,
    expected: Option<f64>,
    tolerance: f64,
}

fn assert_command(
    path: &str,
    scenario_id: &Option<String>,
    seed: u64,
    params: &AssertParams,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let AssertParams {
        stat,
        percentile,
        op,
        expected,
        tolerance,
    } = *params;
    let project = load_project(path)?;
    if op.is_none() {
        let rows = lootloop_api::run_preset_assertions(&project, seed)
            .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
        let all_passed = rows.iter().all(|row| row["passed"].as_bool() == Some(true));
        let json = serde_json::json!({
            "ok": all_passed,
            "command": "assert",
            "mode": "preset",
            "assertions": rows,
        })
        .to_string();
        if all_passed {
            return emit(out, json);
        }
        return match emit(out, json.clone()) {
            Ok(_) => Err((EXIT_ASSERT_FAILED, json)),
            Err(error) => Err(error),
        };
    }
    let op = op.unwrap();
    let expected = expected.unwrap();
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let mut rng = SeededRng::new(seed);
    let result = run_scenario_with_entities(
        &project.sources,
        &scenario,
        &project.variables,
        &project.profiles,
        curves,
        project_entity_instances(&project),
        &mut rng,
    )
    .map_err(map_core)?;
    let outcome = match stat {
        AssertStat::Percentile => {
            lootloop_api::check_percentile(&result.samples, percentile, op, expected, tolerance)
        }
        AssertStat::Mean => lootloop_api::check_mean(&result.samples, op, expected, tolerance),
    };
    let stat_name = match stat {
        AssertStat::Percentile => "percentile",
        AssertStat::Mean => "mean",
    };
    let mut payload = serde_json::json!({
        "ok": outcome.passed,
        "command": "assert",
        "scenario": scenario.id,
        "seed": seed,
        "stat": stat_name,
        "observed": outcome.observed,
        "expected": expected,
        "passed": outcome.passed,
    });
    if stat == AssertStat::Percentile {
        payload["percentile"] = serde_json::json!(percentile);
    }
    let json = payload.to_string();
    if outcome.passed {
        emit(out, json)
    } else {
        match emit(out, json.clone()) {
            Ok(_) => Err((EXIT_ASSERT_FAILED, json)),
            Err(error) => Err(error),
        }
    }
}

fn compare_command(
    path_a: &str,
    path_b: &str,
    scenario_id: &Option<String>,
    seed: u64,
    out: &Option<String>,
) -> Result<String, (u8, String)> {
    let project_a = load_project(path_a)?;
    let project_b = load_project(path_b)?;
    let scenario_a = select_scenario(&project_a, scenario_id)?.clone();
    let scenario_b = select_scenario(&project_b, scenario_id)?.clone();
    let run_one = |project: &ProjectV2, scenario: &lootloop_api::ScenarioDef| {
        let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
        let mut rng = SeededRng::new(seed);
        run_scenario_with_entities(
            &project.sources,
            scenario,
            &project.variables,
            &project.profiles,
            curves,
            project_entity_instances(project),
            &mut rng,
        )
        .map_err(map_core)
    };
    let result_a = run_one(&project_a, &scenario_a)?;
    let result_b = run_one(&project_b, &scenario_b)?;
    let mut items: Vec<&String> = result_a
        .grants_total
        .keys()
        .chain(result_b.grants_total.keys())
        .collect();
    items.sort();
    items.dedup();
    let grants: serde_json::Map<String, serde_json::Value> = items
        .iter()
        .map(|item| {
            let a = result_a.grants_total.get(*item).copied().unwrap_or(0.0);
            let b = result_b.grants_total.get(*item).copied().unwrap_or(0.0);
            (
                (*item).clone(),
                serde_json::json!({ "a": a, "b": b, "delta": b - a }),
            )
        })
        .collect();
    emit(
        out,
        serde_json::json!({
            "ok": true,
            "command": "compare",
            "scenario_a": scenario_a.id,
            "scenario_b": scenario_b.id,
            "seed": seed,
            "attempts_done_a": result_a.attempts_done,
            "attempts_done_b": result_b.attempts_done,
            "grants": grants,
        })
        .to_string(),
    )
}

fn explain_command(
    path: &str,
    scenario_id: &Option<String>,
    variable: &str,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = match scenario_id {
        Some(_) => Some(select_scenario(&project, scenario_id)?.clone()),
        None => None,
    };
    let value =
        lootloop_api::explain_variable(&project, scenario.as_ref(), variable).map_err(map_core)?;
    Ok(value.to_string())
}

fn classify_command(path: &str) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let value = lootloop_api::classify_project(&project).map_err(map_core)?;
    Ok(value.to_string())
}

fn validate_command(path: &str) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let value = lootloop_api::validate_project_v2(&project)
        .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    Ok(value.to_string())
}

fn strip_json_errors_flag(args: Vec<String>) -> Result<(Vec<String>, bool), String> {
    let mut json_errors = false;
    let mut filtered = Vec::new();
    for arg in args {
        if arg == "--json-errors" {
            if json_errors {
                return Err("--json-errors given twice".to_string());
            }
            json_errors = true;
        } else {
            filtered.push(arg);
        }
    }
    Ok((filtered, json_errors))
}

fn print_error(json_errors: bool, code: u8, message: &str) {
    if json_errors {
        eprintln!(
            "{}",
            serde_json::json!({
                "ok": false,
                "code": code,
                "error": message,
            })
        );
    } else {
        eprintln!("error: {message}");
    }
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let (args, json_errors) = match strip_json_errors_flag(raw_args) {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let command = match parse_args(&args) {
        Ok(c) => c,
        Err(e) => {
            if json_errors {
                print_error(true, EXIT_USAGE, &e);
            } else {
                eprintln!("error: {e}\n{USAGE}");
            }
            return ExitCode::from(EXIT_USAGE);
        }
    };
    install_cancel_handler();
    let outcome = match &command {
        Command::Help => {
            println!("{USAGE}");
            return ExitCode::from(EXIT_OK);
        }
        Command::Version => {
            println!(
                "lootloop-cli {} (project schema v2)",
                env!("CARGO_PKG_VERSION")
            );
            return ExitCode::from(EXIT_OK);
        }
        Command::Run {
            path,
            scenario,
            seed,
            runs,
            out,
        } => run_command(path, scenario, *seed, *runs, out),
        Command::Exact {
            path,
            scenario,
            item,
            expected,
            attempts,
        } => exact_command(path, scenario, item, *expected, *attempts),
        Command::Validate { path } => validate_command(path),
        Command::Classify { path } => classify_command(path),
        Command::Explain {
            path,
            scenario,
            variable,
        } => explain_command(path, scenario, variable),
        Command::Migrate { path, out } => migrate_command(path, out),
        Command::Report {
            path,
            scenario,
            seed,
            runs,
            out,
        } => report_command(path, scenario, *seed, *runs, out),
        Command::Assert {
            path,
            scenario,
            seed,
            stat,
            percentile,
            op,
            expected,
            tolerance,
            out,
        } => assert_command(
            path,
            scenario,
            *seed,
            &AssertParams {
                stat: *stat,
                percentile: *percentile,
                op: *op,
                expected: *expected,
                tolerance: *tolerance,
            },
            out,
        ),
        Command::Compare {
            path_a,
            path_b,
            scenario,
            seed,
            out,
        } => compare_command(path_a, path_b, scenario, *seed, out),
        Command::Sweep {
            path,
            scenario,
            variable,
            values,
            seed,
            out,
        } => sweep_command(path, scenario, variable, values, *seed, out),
        Command::Solve {
            path,
            scenario,
            variable,
            track,
            lo,
            hi,
            target,
            stat,
            percentile,
            seed,
            tolerance,
            evals,
            out,
        } => solve_command(
            path,
            scenario,
            variable,
            track,
            *lo,
            *hi,
            *target,
            *stat,
            *percentile,
            *seed,
            *tolerance,
            *evals,
            out,
        ),
        Command::Pareto {
            path,
            scenario,
            variable1,
            values1,
            variable2,
            values2,
            track1,
            track2,
            minimize1,
            minimize2,
            max_obj2,
            seed,
            out,
        } => pareto_command(
            path, scenario, variable1, values1, variable2, values2, track1, track2, *minimize1,
            *minimize2, *max_obj2, *seed, out,
        ),
        Command::AgentCatalog => {
            println!("{}", lootloop_api::agent::operation_catalog());
            return ExitCode::from(EXIT_OK);
        }
        Command::Schema => {
            println!("{SCHEMA_V2}");
            return ExitCode::from(EXIT_OK);
        }
    };
    match outcome {
        Ok(json) => {
            println!("{json}");
            ExitCode::from(EXIT_OK)
        }
        Err((code, message)) if code == EXIT_ASSERT_FAILED || code == EXIT_CANCELLED => {
            println!("{message}");
            ExitCode::from(code)
        }
        Err((code, message)) => {
            print_error(json_errors, code, &message);
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_run_defaults() {
        let args = vec!["run".to_string(), "proj.json".to_string()];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Run {
                path: "proj.json".to_string(),
                scenario: None,
                seed: DEFAULT_SEED,
                runs: 1,
                out: None,
            }
        );
    }

    #[test]
    fn parse_exact_with_scenario_and_seed() {
        let args = vec![
            "run".to_string(),
            "proj.json".to_string(),
            "--scenario".to_string(),
            "farm".to_string(),
            "--seed".to_string(),
            "7".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Run {
                path: "proj.json".to_string(),
                scenario: Some("farm".to_string()),
                seed: 7,
                runs: 1,
                out: None,
            }
        );
        let args = vec![
            "exact".to_string(),
            "proj.json".to_string(),
            "--seed".to_string(),
            "7".to_string(),
        ];
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn parse_validate_command() {
        let args = vec!["validate".to_string(), "proj.json".to_string()];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Validate {
                path: "proj.json".to_string()
            }
        );
        let args = vec![
            "validate".to_string(),
            "proj.json".to_string(),
            "--seed".to_string(),
            "1".to_string(),
        ];
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn schema_asset_is_valid_json_with_v2_const() {
        let value: serde_json::Value = serde_json::from_str(SCHEMA_V2).unwrap();
        assert_eq!(value["properties"]["schema_version"]["const"], 2);
        assert!(SCHEMA_V2.contains("draws_range"));
        assert!(SCHEMA_V2.contains("dice_count"));
        assert_eq!(
            parse_args(&["schema".to_string()]).unwrap(),
            Command::Schema
        );
        assert!(parse_args(&["schema".to_string(), "x".to_string()]).is_err());
    }

    #[test]
    fn parse_sweep_command() {
        let args = vec![
            "sweep".to_string(),
            "p.json".to_string(),
            "--var".to_string(),
            "luck".to_string(),
            "--values".to_string(),
            "0,0.5,2".to_string(),
            "--seed".to_string(),
            "9".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Sweep {
                path: "p.json".to_string(),
                scenario: None,
                variable: "luck".to_string(),
                values: vec![0.0, 0.5, 2.0],
                seed: 9,
                out: None,
            }
        );
        assert!(parse_args(&["sweep".to_string(), "p.json".to_string()]).is_err());
        assert!(
            parse_args(&[
                "sweep".to_string(),
                "p.json".to_string(),
                "--var".to_string(),
                "luck".to_string(),
                "--values".to_string(),
                "1,x".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parse_migrate_command() {
        let args = vec!["migrate".to_string(), "old.json".to_string()];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Migrate {
                path: "old.json".to_string(),
                out: None,
            }
        );
        let args = vec![
            "migrate".to_string(),
            "old.json".to_string(),
            "--out".to_string(),
            "new.json".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Migrate {
                path: "old.json".to_string(),
                out: Some("new.json".to_string()),
            }
        );
        assert!(
            parse_args(&[
                "migrate".to_string(),
                "old.json".to_string(),
                "--seed".to_string(),
                "1".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parse_report_command() {
        let args = vec![
            "report".to_string(),
            "p.json".to_string(),
            "--seed".to_string(),
            "3".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Report {
                path: "p.json".to_string(),
                scenario: None,
                seed: 3,
                runs: 1,
                out: None,
            }
        );
    }

    #[test]
    fn parse_exact_expected_flag() {
        let args = vec![
            "exact".to_string(),
            "p.json".to_string(),
            "--item".to_string(),
            "gold-coin".to_string(),
            "--expected".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Exact {
                path: "p.json".to_string(),
                scenario: None,
                item: Some("gold-coin".to_string()),
                expected: true,
                attempts: false,
            }
        );
    }

    #[test]
    fn parse_version_command() {
        assert_eq!(
            parse_args(&["--version".to_string()]).unwrap(),
            Command::Version
        );
        assert_eq!(parse_args(&["-V".to_string()]).unwrap(), Command::Version);
        assert!(parse_args(&["--version".to_string(), "x".to_string()]).is_err());
    }

    #[test]
    fn parse_runs_flag() {
        let args = vec![
            "run".to_string(),
            "p.json".to_string(),
            "--runs".to_string(),
            "5".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Run {
                path: "p.json".to_string(),
                scenario: None,
                seed: DEFAULT_SEED,
                runs: 5,
                out: None,
            }
        );
        assert!(
            parse_args(&[
                "run".to_string(),
                "p.json".to_string(),
                "--runs".to_string(),
                "0".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parse_attempts_flag_conflicts() {
        let args = vec![
            "exact".to_string(),
            "p.json".to_string(),
            "--attempts".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Exact {
                path: "p.json".to_string(),
                scenario: None,
                item: None,
                expected: false,
                attempts: true,
            }
        );
        assert!(
            parse_args(&[
                "exact".to_string(),
                "p.json".to_string(),
                "--expected".to_string(),
                "--attempts".to_string(),
            ])
            .is_err()
        );
        assert!(
            parse_args(&[
                "exact".to_string(),
                "p.json".to_string(),
                "--item".to_string(),
                "sword".to_string(),
                "--attempts".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parse_assert_command() {
        let args = vec![
            "assert".to_string(),
            "p.json".to_string(),
            "--percentile".to_string(),
            "90".to_string(),
            "--op".to_string(),
            "at-least".to_string(),
            "--expected".to_string(),
            "100".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Assert {
                path: "p.json".to_string(),
                scenario: None,
                seed: DEFAULT_SEED,
                stat: AssertStat::Percentile,
                percentile: 90.0,
                op: Some(lootloop_api::Comparison::AtLeast),
                expected: Some(100.0),
                tolerance: 0.0,
                out: None,
            }
        );
        assert_eq!(
            parse_args(&["assert".to_string(), "p.json".to_string()]).unwrap(),
            Command::Assert {
                path: "p.json".to_string(),
                scenario: None,
                seed: DEFAULT_SEED,
                stat: AssertStat::Percentile,
                percentile: 50.0,
                op: None,
                expected: None,
                tolerance: 0.0,
                out: None,
            }
        );
        assert!(
            parse_args(&[
                "assert".to_string(),
                "p.json".to_string(),
                "--op".to_string(),
                "near".to_string(),
            ])
            .is_err()
        );
        assert!(
            parse_args(&[
                "assert".to_string(),
                "p.json".to_string(),
                "--op".to_string(),
                "near".to_string(),
                "--expected".to_string(),
                "1".to_string(),
                "--percentile".to_string(),
                "101".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parse_compare_command() {
        let args = vec![
            "compare".to_string(),
            "a.json".to_string(),
            "b.json".to_string(),
            "--seed".to_string(),
            "5".to_string(),
        ];
        assert_eq!(
            parse_args(&args).unwrap(),
            Command::Compare {
                path_a: "a.json".to_string(),
                path_b: "b.json".to_string(),
                scenario: None,
                seed: 5,
                out: None,
            }
        );
        assert!(parse_args(&["compare".to_string(), "a.json".to_string()]).is_err());
    }

    #[test]
    fn strip_json_errors_flag_works() {
        let (args, flag) = strip_json_errors_flag(vec![
            "run".to_string(),
            "--json-errors".to_string(),
            "p.json".to_string(),
        ])
        .unwrap();
        assert!(flag);
        assert_eq!(args, vec!["run".to_string(), "p.json".to_string()]);
        let (args, flag) = strip_json_errors_flag(vec!["run".to_string()]).unwrap();
        assert!(!flag);
        assert_eq!(args, vec!["run".to_string()]);
        assert!(
            strip_json_errors_flag(vec![
                "--json-errors".to_string(),
                "--json-errors".to_string(),
            ])
            .is_err()
        );
    }

    #[test]
    fn parse_errors_and_help() {
        assert_eq!(parse_args(&[]).unwrap(), Command::Help);
        assert_eq!(parse_args(&["--help".to_string()]).unwrap(), Command::Help);
        assert!(parse_args(&["bogus".to_string()]).is_err());
        assert!(parse_args(&["run".to_string()]).is_err());
        assert!(
            parse_args(&[
                "run".to_string(),
                "p.json".to_string(),
                "--seed".to_string(),
                "x".to_string()
            ])
            .is_err()
        );
    }
}
