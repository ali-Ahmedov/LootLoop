use std::process::ExitCode;

use lootloop_api::{
    EvalContext, ProjectV2, SweepSpec, curves_map, exact_source_success_probability, merged_inputs,
    parse_project_v2, percentile, run_scenario, run_sweep, sample_mean,
};
use lootloop_core::{FormulaValue, SeededRng};

const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 2;
const EXIT_IO: u8 = 3;
const EXIT_VALIDATION: u8 = 4;
const EXIT_RUNTIME: u8 = 5;
const EXIT_UNSUPPORTED: u8 = 6;

fn exit_for_core(error: &lootloop_core::CoreError) -> u8 {
    match error {
        lootloop_core::CoreError::Validation(_) => EXIT_VALIDATION,
        lootloop_core::CoreError::Unsupported(_) => EXIT_UNSUPPORTED,
        lootloop_core::CoreError::Internal(_) => EXIT_RUNTIME,
    }
}

fn map_core(error: lootloop_core::CoreError) -> (u8, String) {
    let code = exit_for_core(&error);
    (code, error.to_string())
}
const DEFAULT_SEED: u64 = 42;

const USAGE: &str = "usage:\n  lootloop-cli run <project.v2.json> [--scenario ID] [--seed N] [--runs N] [--out FILE]\n  lootloop-cli report <project.v2.json> [--scenario ID] [--seed N] [--runs N] [--out FILE]\n  lootloop-cli exact <project.v2.json> [--scenario ID] [--item ITEM_ID] [--expected | --attempts]\n  lootloop-cli sweep <project.v2.json> --var NAME --values V1,V2,... [--scenario ID] [--seed N] [--out FILE]\n  lootloop-cli validate <project.v2.json>\n  lootloop-cli migrate <project.v1.json> [--out FILE]\n  lootloop-cli schema\n  lootloop-cli --version\n  lootloop-cli --help";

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
    Report {
        path: String,
        scenario: Option<String>,
        seed: u64,
        runs: u64,
        out: Option<String>,
    },
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    match first.as_str() {
        "--help" | "-h" | "help" => return Ok(Command::Help),
        "--version" | "-V" | "version" => {
            if args.len() != 1 {
                return Err("--version takes no arguments".to_string());
            }
            return Ok(Command::Version);
        }
        "schema" => {
            if args.len() != 1 {
                return Err("schema takes no arguments".to_string());
            }
            return Ok(Command::Schema);
        }
        "run" | "exact" | "validate" | "sweep" | "migrate" | "report" => {}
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
    let mut scenario = None;
    let mut seed = DEFAULT_SEED;
    let mut item: Option<String> = None;
    let mut expected = false;
    let mut attempts = false;
    let mut out_file: Option<String> = None;
    let mut runs: u64 = 1;
    let mut sweep_variable: Option<String> = None;
    let mut sweep_values: Option<Vec<f64>> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--scenario" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--scenario requires a value".to_string());
                };
                scenario = Some(value.clone());
                i += 2;
            }
            "--item" if first == "exact" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--item requires a value".to_string());
                };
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
                runs = parsed;
                i += 2;
            }
            "--out" if first == "run" || first == "report" || first == "sweep" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--out requires a value".to_string());
                };
                if out_file.is_some() {
                    return Err("--out given twice".to_string());
                }
                out_file = Some(value.clone());
                i += 2;
            }
            "--var" if first == "sweep" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--var requires a value".to_string());
                };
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
                sweep_values = Some(parsed);
                i += 2;
            }
            "--seed" if first == "run" || first == "sweep" || first == "report" => {
                let Some(value) = args.get(i + 1) else {
                    return Err("--seed requires a value".to_string());
                };
                seed = value
                    .parse::<u64>()
                    .map_err(|_| format!("invalid seed {value}"))?;
                i += 2;
            }
            other => return Err(format!("unknown argument {other}")),
        }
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
        let results = lootloop_api::run_repeated(
            &project.sources,
            &scenario,
            &project.variables,
            &project.profiles,
            curves,
            seed,
            runs,
        )
        .map_err(map_core)?;
        let mut totals: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        for result in &results {
            for (item, qty) in &result.grants_total {
                *totals.entry(item.clone()).or_insert(0.0) += qty;
            }
        }
        let mean_grants: serde_json::Map<String, serde_json::Value> = totals
            .iter()
            .map(|(item, total)| (item.clone(), serde_json::json!(total / runs as f64)))
            .collect();
        let rows: Vec<serde_json::Value> = results
            .iter()
            .enumerate()
            .map(|(index, result)| {
                serde_json::json!({
                    "seed": seed.wrapping_add(index as u64),
                    "attempts_done": result.attempts_done,
                    "stopped_by": result.stopped_by,
                    "grants_total": result.grants_total,
                })
            })
            .collect();
        return emit(
            out,
            serde_json::json!({
                "ok": true,
                "command": "run",
                "scenario": scenario.id,
                "seed": seed,
                "runs": runs,
                "mean_grants_total": mean_grants,
                "results": rows,
            })
            .to_string(),
        );
    }
    let mut rng = SeededRng::new(seed);
    let result = run_scenario(
        &project.sources,
        &scenario,
        &project.variables,
        &project.profiles,
        curves,
        &mut rng,
    )
    .map_err(map_core)?;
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
    emit(
        out,
        serde_json::json!({
            "ok": true,
            "command": "run",
            "scenario": scenario.id,
            "seed": seed,
            "attempts_done": result.attempts_done,
            "stopped_by": result.stopped_by,
            "grants_total": result.grants_total,
            "final_state": final_state,
            "samples": samples_json,
        })
        .to_string(),
    )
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
    let rows = run_sweep(
        &project.sources,
        &scenario,
        &project.variables,
        &project.profiles,
        curves,
        &spec,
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

fn validate_command(path: &str) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let value = lootloop_api::validate_project_v2(&project)
        .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    Ok(value.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}\n{USAGE}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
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
        Command::Migrate { path, out } => migrate_command(path, out),
        Command::Report {
            path,
            scenario,
            seed,
            runs,
            out,
        } => report_command(path, scenario, *seed, *runs, out),
        Command::Sweep {
            path,
            scenario,
            variable,
            values,
            seed,
            out,
        } => sweep_command(path, scenario, variable, values, *seed, out),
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
        Err((code, message)) => {
            eprintln!("error: {message}");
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
