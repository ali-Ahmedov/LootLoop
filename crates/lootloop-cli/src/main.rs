use std::process::ExitCode;

use lootloop_api::{
    EvalContext, ProjectV2, curves_map, exact_source_success_probability, merged_inputs,
    parse_project_v2, percentile, run_scenario, sample_mean,
};
use lootloop_core::SeededRng;

const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 2;
const EXIT_IO: u8 = 3;
const EXIT_VALIDATION: u8 = 4;
const EXIT_RUNTIME: u8 = 5;
const EXIT_UNSUPPORTED: u8 = 6;
const DEFAULT_SEED: u64 = 42;

const USAGE: &str = "usage:\n  lootloop-cli run <project.v2.json> [--scenario ID] [--seed N]\n  lootloop-cli exact <project.v2.json> [--scenario ID]\n  lootloop-cli --help";

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Run {
        path: String,
        scenario: Option<String>,
        seed: u64,
    },
    Exact {
        path: String,
        scenario: Option<String>,
    },
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some(first) = args.first() else {
        return Ok(Command::Help);
    };
    match first.as_str() {
        "--help" | "-h" | "help" => return Ok(Command::Help),
        "run" | "exact" => {}
        other => return Err(format!("unknown command {other}")),
    }
    let Some(path) = args.get(1) else {
        return Err(format!("missing project file for {}", first));
    };
    let mut scenario = None;
    let mut seed = DEFAULT_SEED;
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
            "--seed" if first == "run" => {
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
    if first == "run" {
        Ok(Command::Run {
            path: path.clone(),
            scenario,
            seed,
        })
    } else {
        Ok(Command::Exact {
            path: path.clone(),
            scenario,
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

fn run_command(
    path: &str,
    scenario_id: &Option<String>,
    seed: u64,
) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let mut rng = SeededRng::new(seed);
    let result = run_scenario(
        &project.sources,
        &scenario,
        &project.variables,
        &project.profiles,
        curves,
        &mut rng,
    )
    .map_err(|e| (EXIT_RUNTIME, e.to_string()))?;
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
    Ok(serde_json::json!({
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
    .to_string())
}

fn exact_command(path: &str, scenario_id: &Option<String>) -> Result<String, (u8, String)> {
    let project = load_project(path)?;
    let scenario = select_scenario(&project, scenario_id)?.clone();
    let curves = curves_map(&project.curves).map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let inputs = merged_inputs(&scenario, &project.profiles)
        .map_err(|e| (EXIT_VALIDATION, e.to_string()))?;
    let ctx = EvalContext::new(project.variables.clone(), inputs, curves);
    let probability = exact_source_success_probability(
        &project.sources,
        &scenario.source_id,
        &project.variables,
        &ctx,
    )
    .map_err(|e| match e {
        lootloop_core::CoreError::Unsupported(m) => (EXIT_UNSUPPORTED, m),
        other => (EXIT_RUNTIME, other.to_string()),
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
        Command::Run {
            path,
            scenario,
            seed,
        } => run_command(path, scenario, *seed),
        Command::Exact { path, scenario } => exact_command(path, scenario),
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
