use serde::Deserialize;

use lootloop_core::model::{SelectionConfig as V1SelectionConfig, VariableValue};
use lootloop_core::{
    CategoryV2, CoreError, EvalContext, FormulaOrValue, FormulaValue, ItemV2, OutcomeDef,
    ProjectV2, Result, SCHEMA_VERSION_V2, ScenarioDef, SeededRng, SourceDef, SourceKind, VarKind,
    VariableDef, curves_map, exact_expected_attempts_chance, exact_expected_roll_value,
    exact_source_success_probability, merged_inputs, percentile, sample_mean,
};

#[derive(Debug, Deserialize)]
struct ProjectEnvelopeV2 {
    schema_version: u32,
    project: ProjectV2,
}

pub fn parse_project_v2(json: &str) -> Result<ProjectV2> {
    let envelope: ProjectEnvelopeV2 = serde_json::from_str(json)
        .map_err(|e| CoreError::Validation(format!("invalid v2 project file: {e}")))?;
    if envelope.schema_version != SCHEMA_VERSION_V2 {
        return Err(CoreError::Validation(format!(
            "unsupported schema_version {} (expected {})",
            envelope.schema_version, SCHEMA_VERSION_V2
        )));
    }
    Ok(envelope.project)
}

fn project_entities(project: &ProjectV2) -> lootloop_core::SharedEntities {
    lootloop_core::shared_entities(lootloop_core::entity_runtime(
        &project.entity_defs,
        &project.entity_instances,
    ))
}

pub fn project_entity_instances(project: &ProjectV2) -> lootloop_core::SharedEntities {
    project_entities(project)
}

fn exact_section(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    ctx: &EvalContext,
) -> Result<serde_json::Value> {
    if !scenario.steps.is_empty() {
        return Ok(serde_json::json!({
            "unsupported": "exact queries do not support activity sequences (scenario steps)"
        }));
    }
    let mut exact = match exact_source_success_probability(
        &project.sources,
        &scenario.source_id,
        &project.variables,
        ctx,
    ) {
        Ok(p) => serde_json::json!({ "exact_success_probability": p }),
        Err(CoreError::Unsupported(message)) => {
            serde_json::json!({ "unsupported": message })
        }
        Err(e) => return Err(e),
    };
    match exact_expected_roll_value(
        &project.sources,
        &scenario.source_id,
        &project.variables,
        ctx,
    ) {
        Ok(v) => {
            exact["exact_expected_roll_value"] = serde_json::json!(v);
        }
        Err(CoreError::Unsupported(message)) => {
            exact["expected_roll_value_unsupported"] = serde_json::json!(message);
        }
        Err(e) => return Err(e),
    }
    match exact_expected_attempts_chance(
        &project.sources,
        &scenario.source_id,
        &project.variables,
        ctx,
    ) {
        Ok(v) => {
            exact["exact_expected_attempts"] = serde_json::json!(v);
        }
        Err(CoreError::Unsupported(message)) => {
            exact["expected_attempts_unsupported"] = serde_json::json!(message);
        }
        Err(e) => return Err(e),
    }
    Ok(exact)
}

pub fn scenario_report(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    seed: u64,
) -> Result<serde_json::Value> {
    scenario_report_inner(project, scenario, seed, None)
}

pub fn scenario_report_cancellable(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    seed: u64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<serde_json::Value> {
    scenario_report_inner(project, scenario, seed, Some(cancel))
}

fn scenario_report_inner(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    seed: u64,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<serde_json::Value> {
    let curves = curves_map(&project.curves)?;
    let inputs = merged_inputs(scenario, &project.profiles)?;
    let entities = project_entities(project);
    let ctx = EvalContext::new(project.variables.clone(), inputs, curves.clone())
        .with_entities_shared(entities.clone());
    let exact = exact_section(project, scenario, &ctx)?;
    let mut rng = SeededRng::new(seed);
    let run_result = match cancel {
        Some(flag) => lootloop_core::run_scenario_cancellable_with_entities(
            &project.sources,
            scenario,
            &project.variables,
            &project.profiles,
            curves.clone(),
            &mut rng,
            flag,
            entities,
        ),
        None => lootloop_core::run_scenario_with_entities(
            &project.sources,
            scenario,
            &project.variables,
            &project.profiles,
            curves,
            entities,
            &mut rng,
        ),
    }?;
    let result = run_result;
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
    let samples = if result.samples.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::json!({
            "count": result.samples.len(),
            "mean": sample_mean(&result.samples),
            "stddev": lootloop_core::stddev(&result.samples),
            "stderr_mean": lootloop_core::stderr_mean(&result.samples),
            "p50": percentile(&result.samples, 50.0),
            "p90": percentile(&result.samples, 90.0),
            "series": if result.samples.len() <= 10_000 {
                serde_json::json!(result.samples)
            } else {
                serde_json::Value::Null
            },
        })
    };
    let mut report = serde_json::json!({
        "project": project.id,
        "scenario": scenario.id,
        "source": scenario.source_id,
        "seed": seed,
        "exact": exact,
        "attempts_done": result.attempts_done,
        "stopped_by": result.stopped_by,
        "grants_total": result.grants_total,
        "inventory": result.inventory,
        "final_state": final_state,
        "samples": samples,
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
        report["samples_multi"] = serde_json::Value::Object(multi);
    }
    report["provenance"] = serde_json::json!({
        "seed": seed,
        "streams_used": result.streams_used,
        "engine_version": env!("CARGO_PKG_VERSION"),
        "attempts_done": result.attempts_done,
        "stopped_by": result.stopped_by,
    });
    if scenario.track_events {
        report["trace"] = serde_json::json!(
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
    Ok(report)
}

pub fn scenario_report_multi(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    base_seed: u64,
    runs: u64,
) -> Result<serde_json::Value> {
    scenario_report_multi_inner(project, scenario, base_seed, runs, None)
}

pub fn scenario_report_multi_cancellable(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    base_seed: u64,
    runs: u64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<serde_json::Value> {
    scenario_report_multi_inner(project, scenario, base_seed, runs, Some(cancel))
}

fn scenario_report_multi_inner(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    base_seed: u64,
    runs: u64,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<serde_json::Value> {
    let curves = curves_map(&project.curves)?;
    let inputs = merged_inputs(scenario, &project.profiles)?;
    let entities = project_entities(project);
    let ctx = EvalContext::new(project.variables.clone(), inputs, curves.clone())
        .with_entities_shared(entities.clone());
    let exact = exact_section(project, scenario, &ctx)?;
    let results = match cancel {
        Some(flag) => lootloop_core::run_repeated_cancellable_with_entities(
            &project.sources,
            scenario,
            &project.variables,
            &project.profiles,
            curves,
            lootloop_core::RepeatedRuns { base_seed, runs },
            flag,
            entities,
        ),
        None => lootloop_core::run_repeated_with_entities(
            &project.sources,
            scenario,
            &project.variables,
            &project.profiles,
            curves,
            lootloop_core::RepeatedRuns { base_seed, runs },
            entities,
        ),
    }?;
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
                "seed": base_seed.wrapping_add(index as u64),
                "attempts_done": result.attempts_done,
                "stopped_by": result.stopped_by,
                "grants_total": result.grants_total,
                "inventory": result.inventory,
                "final_state": result.final_state.iter().map(|(k, v)| (k.clone(), serde_json::to_value(v).unwrap_or(serde_json::Value::Null))).collect::<serde_json::Map<String, serde_json::Value>>(),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "project": project.id,
        "scenario": scenario.id,
        "source": scenario.source_id,
        "seed": base_seed,
        "runs": runs,
        "exact": exact,
        "mean_grants_total": mean_grants,
        "results": rows,
    }))
}

fn sanitize_variable_id(raw: &str, taken: &mut std::collections::HashSet<String>) -> String {
    let mut cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        cleaned = format!("_{cleaned}");
    }
    if lootloop_core::is_valid_identifier(&cleaned) && !taken.contains(&cleaned) {
        taken.insert(cleaned.clone());
        return cleaned;
    }
    let mut suffix = 2u32;
    loop {
        let candidate = format!("{cleaned}_{suffix}");
        if lootloop_core::is_valid_identifier(&candidate) && !taken.contains(&candidate) {
            taken.insert(candidate.clone());
            return candidate;
        }
        suffix += 1;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn solve_for_target(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    variable: &str,
    track_variable: &str,
    lo: f64,
    hi: f64,
    target: f64,
    use_percentile: Option<f64>,
    seed: u64,
    tolerance: f64,
    max_evals: usize,
) -> Result<serde_json::Value> {
    if !lo.is_finite() || !hi.is_finite() || lo >= hi {
        return Err(CoreError::Validation(format!(
            "solve bounds must be finite with lo < hi (got {lo}..{hi})"
        )));
    }
    if !target.is_finite() || !tolerance.is_finite() || tolerance < 0.0 || max_evals < 3 {
        return Err(CoreError::Validation(
            "solve requires finite target, non-negative tolerance, and at least 3 evaluations"
                .to_string(),
        ));
    }
    let curves = curves_map(&project.curves)?;
    let variable_def = project
        .variables
        .iter()
        .find(|v| v.id == variable)
        .ok_or_else(|| {
            CoreError::Validation(format!("solve variable {variable} is not defined"))
        })?;
    if variable_def.role != lootloop_core::VarRole::Input {
        return Err(CoreError::Validation(format!(
            "solve variable {variable} must be an input variable"
        )));
    }
    let evaluate = |value: f64| -> Result<(f64, Option<(f64, f64)>)> {
        let mut trial = scenario.clone();
        trial.track_variable = Some(track_variable.to_string());
        trial
            .inputs
            .insert(variable.to_string(), FormulaValue::Num(value));
        let mut rng = SeededRng::new(seed);
        let result = lootloop_core::run_scenario_with_entities(
            &project.sources,
            &trial,
            &project.variables,
            &project.profiles,
            curves.clone(),
            project_entities(project),
            &mut rng,
        )?;
        let statistic = match use_percentile {
            Some(p) => percentile(&result.samples, p),
            None => sample_mean(&result.samples),
        }
        .ok_or_else(|| {
            CoreError::Validation(format!(
                "solve produced no samples for tracked variable {track_variable}"
            ))
        })?;
        Ok((
            statistic,
            lootloop_core::confidence_interval(&result.samples, 0.95),
        ))
    };
    let (mut lo_value, _) = evaluate(lo)?;
    let (mut hi_value, _) = evaluate(hi)?;
    let mut evaluations = 2usize;
    let bracketed =
        (lo_value <= target && target <= hi_value) || (hi_value <= target && target <= lo_value);
    if !bracketed {
        return Err(CoreError::Validation(format!(
            "target {target} not bracketed by [{lo_value}, {hi_value}] on [{lo}, {hi}]"
        )));
    }
    let increasing = hi_value >= lo_value;
    let (mut best_x, mut best_value, mut best_ci) =
        if (lo_value - target).abs() <= (hi_value - target).abs() {
            (lo, lo_value, None)
        } else {
            (hi, hi_value, None)
        };
    let mut a = lo;
    let mut b = hi;
    loop {
        if evaluations >= max_evals || (best_value - target).abs() <= tolerance {
            break;
        }
        let mid = a + (b - a) / 2.0;
        if !mid.is_finite() || mid == a || mid == b {
            break;
        }
        let (value, ci) = evaluate(mid)?;
        evaluations += 1;
        if (value - target).abs() < (best_value - target).abs() {
            best_x = mid;
            best_value = value;
            best_ci = ci;
        }
        if increasing {
            if value < target {
                a = mid;
                lo_value = value;
            } else {
                b = mid;
                hi_value = value;
            }
        } else if value > target {
            a = mid;
            lo_value = value;
        } else {
            b = mid;
            hi_value = value;
        }
        let _ = (lo_value, hi_value);
    }
    Ok(serde_json::json!({
        "ok": true,
        "command": "solve",
        "variable": variable,
        "track_variable": track_variable,
        "value": best_x,
        "target": target,
        "target_achieved": best_value,
        "tolerance": tolerance,
        "within_tolerance": (best_value - target).abs() <= tolerance,
        "evaluations": evaluations,
        "seed": seed,
        "bracket": [a, b],
        "ci95": best_ci.map(|(lo, hi)| serde_json::json!([lo, hi])),
        "ci95_method": "normal approximation (mean ± 1.96·stderr)",
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn pareto_frontier(
    project: &ProjectV2,
    scenario: &ScenarioDef,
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
) -> Result<serde_json::Value> {
    if values1.is_empty() || values2.is_empty() {
        return Err(CoreError::Validation(
            "pareto requires at least one value per variable".to_string(),
        ));
    }
    for variable in [variable1, variable2] {
        let def = project
            .variables
            .iter()
            .find(|v| v.id == variable)
            .ok_or_else(|| {
                CoreError::Validation(format!("pareto variable {variable} is not defined"))
            })?;
        if def.role != lootloop_core::VarRole::Input {
            return Err(CoreError::Validation(format!(
                "pareto variable {variable} must be an input variable"
            )));
        }
    }
    let curves = curves_map(&project.curves)?;
    let entities = project_entities(project);
    let evaluate = |v1: f64, v2: f64, track: &str| -> Result<f64> {
        let mut trial = scenario.clone();
        trial.track_variable = Some(track.to_string());
        trial
            .inputs
            .insert(variable1.to_string(), FormulaValue::Num(v1));
        trial
            .inputs
            .insert(variable2.to_string(), FormulaValue::Num(v2));
        let mut rng = SeededRng::new(seed);
        let result = lootloop_core::run_scenario_with_entities(
            &project.sources,
            &trial,
            &project.variables,
            &project.profiles,
            curves.clone(),
            entities.clone(),
            &mut rng,
        )?;
        sample_mean(&result.samples).ok_or_else(|| {
            CoreError::Validation(format!(
                "pareto produced no samples for tracked variable {track}"
            ))
        })
    };
    let dominates = |a: (f64, f64), b: (f64, f64)| {
        let better_or_equal = |x: f64, y: f64, minimize: bool| {
            if minimize { x <= y } else { x >= y }
        };
        let strictly_better = |x: f64, y: f64, minimize: bool| {
            if minimize { x < y } else { x > y }
        };
        better_or_equal(a.0, b.0, minimize1)
            && better_or_equal(a.1, b.1, minimize2)
            && (strictly_better(a.0, b.0, minimize1) || strictly_better(a.1, b.1, minimize2))
    };
    let mut points: Vec<serde_json::Value> = Vec::new();
    let mut objectives: Vec<(f64, f64, usize, usize)> = Vec::new();
    for (i, v1) in values1.iter().enumerate() {
        for (j, v2) in values2.iter().enumerate() {
            let obj1 = evaluate(*v1, *v2, track1)?;
            let obj2 = evaluate(*v1, *v2, track2)?;
            objectives.push((obj1, obj2, i, j));
        }
    }
    let feasible = |obj2: f64| max_obj2.is_none_or(|max| obj2 <= max);
    let frontier: Vec<usize> = objectives
        .iter()
        .enumerate()
        .filter(|(index, (o1, o2, _, _))| {
            feasible(*o2)
                && !objectives
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, p2, _, _))| feasible(*p2))
                    .any(|(other_index, (p1, p2, _, _))| {
                        other_index != *index && dominates((*p1, *p2), (*o1, *o2))
                    })
        })
        .map(|(index, _)| index)
        .collect();
    for (index, (obj1, obj2, i, j)) in objectives.iter().enumerate() {
        points.push(serde_json::json!({
            "index": index,
            "values": { variable1: values1[*i], variable2: values2[*j] },
            "objectives": [obj1, obj2],
            "feasible": feasible(*obj2),
            "pareto": frontier.contains(&index),
        }));
    }
    Ok(serde_json::json!({
        "ok": true,
        "command": "pareto",
        "direction": {
            "objective1": if minimize1 { "minimize" } else { "maximize" },
            "objective2": if minimize2 { "minimize" } else { "maximize" },
        },
        "seed": seed,
        "points": points,
        "frontier": frontier,
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn run_until_stable(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    track_variable: &str,
    min_runs: u64,
    max_runs: u64,
    relative_tolerance: f64,
    seed: u64,
) -> Result<serde_json::Value> {
    if min_runs < 2 || max_runs < min_runs {
        return Err(CoreError::Validation(
            "run_until_stable requires 2 <= min_runs <= max_runs".to_string(),
        ));
    }
    if !relative_tolerance.is_finite() || relative_tolerance <= 0.0 {
        return Err(CoreError::Validation(
            "run_until_stable requires a positive finite relative tolerance".to_string(),
        ));
    }
    let curves = curves_map(&project.curves)?;
    let entities = project_entities(project);
    let mut tracked_scenario = scenario.clone();
    tracked_scenario.track_variable = Some(track_variable.to_string());
    let mut run_means: Vec<f64> = Vec::new();
    let mut runs_done: u64 = 0;
    let mut reason = "max_runs";
    while runs_done < max_runs {
        let mut rng = SeededRng::new(seed.wrapping_add(runs_done));
        let result = lootloop_core::run_scenario_with_entities(
            &project.sources,
            &tracked_scenario,
            &project.variables,
            &project.profiles,
            curves.clone(),
            entities.clone(),
            &mut rng,
        )?;
        let Some(run_mean) = sample_mean(&result.samples) else {
            return Err(CoreError::Validation(format!(
                "run_until_stable produced no samples for {track_variable}"
            )));
        };
        run_means.push(run_mean);
        runs_done += 1;
        if runs_done >= min_runs && lootloop_core::mean_is_stable(&run_means, relative_tolerance) {
            reason = "stable";
            break;
        }
    }
    let stable = reason == "stable";
    Ok(serde_json::json!({
        "ok": true,
        "command": "run_until_stable",
        "stable": stable,
        "reason": reason,
        "runs": runs_done,
        "min_runs": min_runs,
        "max_runs": max_runs,
        "relative_tolerance": relative_tolerance,
        "mean_of_run_means": sample_mean(&run_means),
        "ci95_of_run_means": lootloop_core::t_confidence_interval(&run_means, 0.95),
        "ci95_method": "Student-t (mean of per-run means)",
        "seed": seed,
        "track_variable": track_variable,
    }))
}

pub fn rare_event_estimate(
    project: &ProjectV2,
    scenario: &ScenarioDef,
    variable: &str,
    threshold: f64,
    trials: u64,
    seed: u64,
) -> Result<serde_json::Value> {
    if trials == 0 || trials > 1_000_000 {
        return Err(CoreError::Validation(
            "rare_event_estimate requires 1..=1000000 trials".to_string(),
        ));
    }
    if !threshold.is_finite() {
        return Err(CoreError::Validation(
            "rare_event_estimate threshold must be finite".to_string(),
        ));
    }
    let curves = curves_map(&project.curves)?;
    let entities = project_entities(project);
    let mut successes: u64 = 0;
    for index in 0..trials {
        let mut rng = SeededRng::new(seed.wrapping_add(index));
        let result = lootloop_core::run_scenario_with_entities(
            &project.sources,
            scenario,
            &project.variables,
            &project.profiles,
            curves.clone(),
            entities.clone(),
            &mut rng,
        )?;
        let value = result
            .final_state
            .get(variable)
            .and_then(|v| v.as_num())
            .ok_or_else(|| {
                CoreError::Validation(format!(
                    "rare_event_estimate variable {variable} has no numeric final state"
                ))
            })?;
        if value >= threshold {
            successes += 1;
        }
    }
    let rate = successes as f64 / trials as f64;
    Ok(serde_json::json!({
        "ok": true,
        "command": "rare_event_estimate",
        "variable": variable,
        "threshold": threshold,
        "trials": trials,
        "successes": successes,
        "rate": rate,
        "wilson95": lootloop_core::wilson_interval(successes, trials, 0.95),
        "method": "Wilson score interval on Bernoulli run outcomes; prefer exact enumeration where supported",
        "seed": seed,
    }))
}

pub fn explain_variable(
    project: &ProjectV2,
    scenario: Option<&ScenarioDef>,
    variable: &str,
) -> Result<serde_json::Value> {
    let curves = curves_map(&project.curves)?;
    let inputs = match scenario {
        Some(scenario) => merged_inputs(scenario, &project.profiles)?,
        None => std::collections::HashMap::new(),
    };
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let ctx = EvalContext::new(project.variables.clone(), inputs, curves)
        .with_entities_shared(project_entities(project))
        .with_unit_defs(project.unit_defs.clone())
        .with_resolution_log(log.clone());
    let value = ctx
        .resolve(variable)
        .map_err(|e| CoreError::Validation(e.to_string()))?;
    let resolutions: Vec<serde_json::Value> = log
        .borrow()
        .iter()
        .map(|(name, value)| serde_json::json!({"name": name, "value": value}))
        .collect();
    Ok(serde_json::json!({
        "ok": true,
        "command": "explain",
        "variable": variable,
        "value": value,
        "resolutions": resolutions,
    }))
}

pub fn run_preset_assertions(
    project: &ProjectV2,
    base_seed: u64,
) -> Result<Vec<serde_json::Value>> {
    let curves = curves_map(&project.curves)?;
    let mut rows = Vec::new();
    for assertion in &project.assertions {
        let scenario = project
            .scenarios
            .iter()
            .find(|s| s.id == assertion.scenario_id)
            .ok_or_else(|| {
                CoreError::Validation(format!(
                    "assertion {} references unknown scenario {}",
                    assertion.id, assertion.scenario_id
                ))
            })?
            .clone();
        let mut tracked_scenario = scenario.clone();
        tracked_scenario.track_variable = Some(assertion.variable.clone());
        let mut rng = SeededRng::new(assertion.seed.unwrap_or(base_seed));
        let result = lootloop_core::run_scenario_with_entities(
            &project.sources,
            &tracked_scenario,
            &project.variables,
            &project.profiles,
            curves.clone(),
            project_entities(project),
            &mut rng,
        )?;
        let op = match assertion.op.as_str() {
            "at-least" => lootloop_core::Comparison::AtLeast,
            "at-most" => lootloop_core::Comparison::AtMost,
            "near" => lootloop_core::Comparison::Near,
            other => {
                return Err(CoreError::Validation(format!(
                    "assertion {} has invalid op {other}",
                    assertion.id
                )));
            }
        };
        let outcome = match assertion.stat.as_str() {
            "percentile" => lootloop_core::check_percentile(
                &result.samples,
                assertion.percentile.unwrap_or(50.0),
                op,
                assertion.expected,
                assertion.tolerance.unwrap_or(0.0),
            ),
            "mean" => lootloop_core::check_mean(
                &result.samples,
                op,
                assertion.expected,
                assertion.tolerance.unwrap_or(0.0),
            ),
            other => {
                return Err(CoreError::Validation(format!(
                    "assertion {} has invalid stat {other}",
                    assertion.id
                )));
            }
        };
        rows.push(serde_json::json!({
            "id": assertion.id,
            "scenario": assertion.scenario_id,
            "variable": assertion.variable,
            "stat": assertion.stat,
            "observed": outcome.observed,
            "expected": assertion.expected,
            "passed": outcome.passed,
        }));
    }
    Ok(rows)
}

pub fn migrate_v1_project(v1: &lootloop_core::model::Project) -> ProjectV2 {
    migrate_v1_project_with_report(v1).0
}

pub fn migrate_v1_project_with_report(
    v1: &lootloop_core::model::Project,
) -> (ProjectV2, Vec<String>) {
    let mut taken_ids = std::collections::HashSet::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut variables: Vec<VariableDef> = Vec::new();
    for variable in &v1.variables {
        let id = sanitize_variable_id(&variable.id, &mut taken_ids);
        if id != variable.id {
            warnings.push(format!(
                "variable id '{}' renamed to '{id}' during migration",
                variable.id
            ));
        }
        match &variable.value {
            VariableValue::Numeric(n) => {
                variables.push(VariableDef::input(
                    &id,
                    VarKind::Number,
                    FormulaValue::Num(*n),
                ));
            }
            VariableValue::Tag(tag) => {
                let mut def =
                    VariableDef::input(&id, VarKind::Choice, FormulaValue::Choice(tag.clone()));
                def.options = vec![tag.clone()];
                warnings.push(format!(
                    "variable {id}: tag value '{tag}' became a choice with that single option; other values must be added to options after migration"
                ));
                variables.push(def);
            }
        }
    }
    let project = ProjectV2 {
        id: v1.id.clone(),
        name: v1.name.clone(),
        items: v1
            .items
            .iter()
            .map(|item| ItemV2 {
                id: item.id.clone(),
                name: item.name.clone(),
                category_id: item.category_id.clone(),
                properties: std::collections::HashMap::new(),
            })
            .collect(),
        categories: v1
            .categories
            .iter()
            .map(|category| CategoryV2 {
                id: category.id.clone(),
                name: category.name.clone(),
            })
            .collect(),
        variables,
        curves: Vec::new(),
        sources: v1
            .reward_tables
            .iter()
            .map(|table| {
                let (kind, draws, draws_range, replacement) = match &table.selection {
                    V1SelectionConfig::WeightedSingle => {
                        (SourceKind::WeightedSingle, None, None, None)
                    }
                    V1SelectionConfig::IndependentRolls => {
                        (SourceKind::IndependentRolls, None, None, None)
                    }
                    V1SelectionConfig::MultipleWeighted { draws, replacement } => (
                        SourceKind::MultipleWeighted,
                        None,
                        Some(*draws),
                        Some(*replacement),
                    ),
                };
                SourceDef {
                    id: table.id.clone(),
                    name: table.name.clone(),
                    kind,
                    draws,
                    draws_range,
                    replacement,
                    outcomes: table
                        .outcomes
                        .iter()
                        .map(|outcome| OutcomeDef {
                            id: outcome.id.clone(),
                            enabled: outcome.enabled,
                            condition: None,
                            item_id: Some(outcome.item_id.clone()),
                            weight: Some(FormulaOrValue::literal(outcome.weight)),
                            probability: outcome.probability.map(FormulaOrValue::literal),
                            quantity: Some(lootloop_core::GrantQuantity::Range {
                                min: FormulaOrValue::literal(outcome.quantity.min as f64),
                                max: FormulaOrValue::literal(outcome.quantity.max as f64),
                            }),
                            effects: Vec::new(),
                        })
                        .collect(),
                    ..SourceDef::default()
                }
            })
            .collect(),
        profiles: Vec::new(),
        scenarios: v1
            .reward_sources
            .iter()
            .map(|source| ScenarioDef {
                id: source.id.clone(),
                name: source.name.clone(),
                source_id: source.table_id.clone(),
                attempts: Some(FormulaOrValue::literal(100.0)),
                ..ScenarioDef::default()
            })
            .collect(),
        assertions: Vec::new(),
        entity_defs: Vec::new(),
        entity_instances: Vec::new(),
        subsystems: Vec::new(),
        unit_defs: Vec::new(),
    };
    (project, warnings)
}

pub fn classify_project(project: &ProjectV2) -> Result<serde_json::Value> {
    let mut levels = serde_json::Map::new();
    let formula_result = EvalContext::new(
        project.variables.clone(),
        std::collections::HashMap::new(),
        curves_map(&project.curves).unwrap_or_default(),
    )
    .with_entities_shared(project_entities(project))
    .with_unit_defs(project.unit_defs.clone())
    .validate();
    levels.insert(
        "FORMULA_VALID".to_string(),
        serde_json::json!({
            "passed": formula_result.is_ok(),
            "evidence": formula_result.err().map(|e| e.to_string()),
        }),
    );
    let model_result = (|| -> Result<()> {
        curves_map(&project.curves)?;
        lootloop_core::validate_sources(&project.sources)?;
        lootloop_core::validate_effect_targets(&project.variables, &project.sources, &project.id)?;
        Ok(())
    })();
    levels.insert(
        "MODEL_VALID".to_string(),
        serde_json::json!({
            "passed": model_result.is_ok(),
            "evidence": model_result.err().map(|e| e.to_string()),
        }),
    );
    let config_result = validate_project_v2(project);
    levels.insert(
        "CONFIG_VALID".to_string(),
        serde_json::json!({
            "passed": config_result.is_ok(),
            "evidence": config_result.err().map(|e| e.to_string()),
        }),
    );
    let contracts_result = validate_subsystems(project);
    levels.insert(
        "CONTRACTS_VALID".to_string(),
        serde_json::json!({
            "passed": contracts_result.is_ok(),
            "evidence": contracts_result.err().map(|e| e.to_string()),
        }),
    );
    let first_scenario = project.scenarios.first();
    let (state_ok, sample_count) = match first_scenario {
        Some(scenario) => match scenario_report(project, scenario, 42) {
            Ok(report) => {
                let count = report["samples"]["count"].as_u64().unwrap_or(0);
                (true, count)
            }
            Err(_) => (false, 0),
        },
        None => (false, 0),
    };
    levels.insert(
        "STATE_TRANSITIONS_VALID".to_string(),
        serde_json::json!({
            "passed": state_ok,
            "evidence": if state_ok {
                serde_json::json!(format!("scenario {} executed at seed 42", first_scenario.map(|s| s.id.as_str()).unwrap_or_default()))
            } else {
                serde_json::json!("no scenario executed successfully at seed 42")
            },
        }),
    );
    levels.insert(
        "STATISTICALLY_SUPPORTED".to_string(),
        serde_json::json!({
            "passed": sample_count >= 1000,
            "evidence": format!("{sample_count} tracked samples at seed 42 (threshold 1000)"),
        }),
    );
    let (assertions_passed, assertions_evidence) = if project.assertions.is_empty() {
        (false, "no bundled assertions in project".to_string())
    } else {
        match run_preset_assertions(project, 42) {
            Ok(rows) => {
                let passed = rows.iter().all(|row| row["passed"].as_bool() == Some(true));
                (
                    passed,
                    if passed {
                        format!(
                            "{} bundled assertion(s) passed at seed 42",
                            project.assertions.len()
                        )
                    } else {
                        "bundled assertions did not all pass at seed 42".to_string()
                    },
                )
            }
            Err(error) => (false, error.to_string()),
        }
    };
    levels.insert(
        "SCENARIO_VERIFIED".to_string(),
        serde_json::json!({
            "passed": assertions_passed,
            "evidence": assertions_evidence,
        }),
    );
    levels.insert(
        "BALANCE_CERTIFIED".to_string(),
        serde_json::json!({
            "passed": false,
            "evidence": "balance certification requires explicit external acceptance criteria; the engine does not certify balance from the project file alone",
        }),
    );
    Ok(serde_json::json!({
        "ok": true,
        "command": "classify",
        "project": project.id,
        "levels": levels,
    }))
}

fn validate_entities(project: &ProjectV2) -> Result<()> {
    let mut def_ids: Vec<&str> = Vec::new();
    for (i, def) in project.entity_defs.iter().enumerate() {
        if def_ids.contains(&def.id.as_str()) {
            return Err(CoreError::Validation(format!(
                "project.entity_defs[{i}].id: duplicate entity def id {}",
                def.id
            )));
        }
        def_ids.push(&def.id);
        let mut prop_ids: Vec<&str> = Vec::new();
        for prop in &def.properties {
            if prop_ids.contains(&prop.id.as_str()) {
                return Err(CoreError::Validation(format!(
                    "project.entity_defs[{i}].properties: duplicate property {} on {}",
                    prop.id, def.id
                )));
            }
            prop_ids.push(&prop.id);
            if !prop.kind.matches(&prop.default) {
                return Err(CoreError::Validation(format!(
                    "project.entity_defs[{i}].properties: property {} default does not match its kind on {}",
                    prop.id, def.id
                )));
            }
            if let Some(ref_def) = &prop.ref_def
                && !project.entity_defs.iter().any(|d| &d.id == ref_def)
            {
                return Err(CoreError::Validation(format!(
                    "project.entity_defs[{i}].properties: property {} references unknown entity def {ref_def} on {}",
                    prop.id, def.id
                )));
            }
        }
    }
    let mut instance_ids: Vec<&str> = Vec::new();
    for (i, instance) in project.entity_instances.iter().enumerate() {
        if instance_ids.contains(&instance.id.as_str()) {
            return Err(CoreError::Validation(format!(
                "project.entity_instances[{i}].id: duplicate entity instance id {}",
                instance.id
            )));
        }
        instance_ids.push(&instance.id);
        let Some(def) = project.entity_defs.iter().find(|d| d.id == instance.def_id) else {
            return Err(CoreError::Validation(format!(
                "project.entity_instances[{i}].def_id: instance {} references unknown entity def {}",
                instance.id, instance.def_id
            )));
        };
        for (key, value) in &instance.values {
            let Some(prop) = def.properties.iter().find(|p| &p.id == key) else {
                return Err(CoreError::Validation(format!(
                    "project.entity_instances[{i}].values: instance {} sets unknown property {key} on {}",
                    instance.id, def.id
                )));
            };
            if !prop.kind.matches(value) {
                return Err(CoreError::Validation(format!(
                    "project.entity_instances[{i}].values: instance {} property {key} does not match its kind",
                    instance.id
                )));
            }
            if let (Some(ref_def), lootloop_core::FormulaValue::Choice(target_id)) =
                (&prop.ref_def, value)
                && !target_id.is_empty()
                && !project
                    .entity_instances
                    .iter()
                    .any(|other| other.def_id == *ref_def && &other.id == target_id)
            {
                return Err(CoreError::Validation(format!(
                    "project.entity_instances[{i}].values: instance {} property {key} references unknown instance {target_id} in {ref_def}",
                    instance.id
                )));
            }
        }
    }
    for (i, variable) in project.variables.iter().enumerate() {
        if let Some(spec) = &variable.aggregate {
            let Some(def) = project.entity_defs.iter().find(|d| d.id == spec.entity) else {
                return Err(CoreError::Validation(format!(
                    "project.variables[{i}].aggregate.entity: variable {} references unknown entity def {}",
                    variable.id, spec.entity
                )));
            };
            if spec.op != lootloop_core::AggregateOp::Count {
                let Some(prop) = def.properties.iter().find(|p| p.id == spec.property) else {
                    return Err(CoreError::Validation(format!(
                        "project.variables[{i}].aggregate.property: variable {} references unknown property {} on {}",
                        variable.id, spec.property, spec.entity
                    )));
                };
                if prop.kind != lootloop_core::VarKind::Number {
                    return Err(CoreError::Validation(format!(
                        "project.variables[{i}].aggregate.property: variable {} aggregates non-numeric property {}",
                        variable.id, spec.property
                    )));
                }
            }
            if let Some(filter) = &spec.filter_property {
                let Some(prop) = def.properties.iter().find(|p| &p.id == filter) else {
                    return Err(CoreError::Validation(format!(
                        "project.variables[{i}].aggregate.filter_property: variable {} references unknown filter property {filter} on {}",
                        variable.id, spec.entity
                    )));
                };
                let kind_ok = if spec.filter_value.is_some() {
                    matches!(
                        prop.kind,
                        lootloop_core::VarKind::Reference | lootloop_core::VarKind::Choice
                    )
                } else {
                    prop.kind == lootloop_core::VarKind::Bool
                };
                if !kind_ok {
                    return Err(CoreError::Validation(format!(
                        "project.variables[{i}].aggregate.filter_property: variable {} filter property {filter} has incompatible kind {:?}",
                        variable.id, prop.kind
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_unit_defs(project: &ProjectV2) -> Result<()> {
    let mut seen: Vec<&str> = Vec::new();
    for (i, def) in project.unit_defs.iter().enumerate() {
        if seen.contains(&def.id.as_str()) {
            return Err(CoreError::Validation(format!(
                "project.unit_defs[{i}].id: duplicate unit id {}",
                def.id
            )));
        }
        seen.push(&def.id);
        if !def.factor.is_finite() || def.factor <= 0.0 {
            return Err(CoreError::Validation(format!(
                "project.unit_defs[{i}].factor: unit {} factor {} must be finite and > 0",
                def.id, def.factor
            )));
        }
        if let Some(base) = &def.base
            && !project.unit_defs.iter().any(|d| &d.id == base)
        {
            return Err(CoreError::Validation(format!(
                "project.unit_defs[{i}].base: unit {} references unknown base unit {base}",
                def.id
            )));
        }
    }
    let units: std::collections::HashMap<String, lootloop_core::UnitDef> = project
        .unit_defs
        .iter()
        .cloned()
        .map(|def| (def.id.clone(), def))
        .collect();
    for def in &project.unit_defs {
        let mut current = def.id.clone();
        let mut visited: Vec<String> = Vec::new();
        loop {
            if visited.contains(&current) {
                return Err(CoreError::Validation(format!(
                    "project.unit_defs: unit conversion cycle involving {current}"
                )));
            }
            visited.push(current.clone());
            match units.get(&current).and_then(|d| d.base.clone()) {
                Some(base) => current = base,
                None => break,
            }
        }
    }
    Ok(())
}

fn validate_subsystems(project: &ProjectV2) -> Result<()> {
    let mut seen: Vec<&str> = Vec::new();
    for (i, subsystem) in project.subsystems.iter().enumerate() {
        if seen.contains(&subsystem.id.as_str()) {
            return Err(CoreError::Validation(format!(
                "project.subsystems[{i}].id: duplicate subsystem id {}",
                subsystem.id
            )));
        }
        seen.push(&subsystem.id);
        if !project
            .scenarios
            .iter()
            .any(|s| s.id == subsystem.scenario_id)
        {
            return Err(CoreError::Validation(format!(
                "project.subsystems[{i}].scenario_id: subsystem {} references unknown scenario {}",
                subsystem.id, subsystem.scenario_id
            )));
        }
        for output in &subsystem.outputs {
            if !project.variables.iter().any(|v| &v.id == output) {
                return Err(CoreError::Validation(format!(
                    "project.subsystems[{i}].outputs: subsystem {} declares unknown output variable {output}",
                    subsystem.id
                )));
            }
        }
        for required in &subsystem.requires {
            match project.variables.iter().find(|v| &v.id == required) {
                Some(def) if def.role == lootloop_core::VarRole::Input => {}
                Some(def) => {
                    return Err(CoreError::Validation(format!(
                        "project.subsystems[{i}].requires: subsystem {} requires {required} but it has role {:?} (input required)",
                        subsystem.id, def.role
                    )));
                }
                None => {
                    return Err(CoreError::Validation(format!(
                        "project.subsystems[{i}].requires: subsystem {} requires unknown variable {required}",
                        subsystem.id
                    )));
                }
            }
        }
    }
    Ok(())
}

pub fn validate_project_v2(project: &ProjectV2) -> Result<serde_json::Value> {
    lootloop_core::validate_sources(&project.sources)?;
    curves_map(&project.curves)?;
    EvalContext::new(
        project.variables.clone(),
        std::collections::HashMap::new(),
        std::collections::HashMap::new(),
    )
    .with_entities_shared(project_entities(project))
    .with_unit_defs(project.unit_defs.clone())
    .validate()
    .map_err(|e| CoreError::Validation(e.to_string()))?;
    validate_entities(project)?;
    validate_unit_defs(project)?;
    validate_subsystems(project)?;
    lootloop_core::validate_effect_targets(&project.variables, &project.sources, &project.id)?;
    for (i, scenario) in project.scenarios.iter().enumerate() {
        if !project.sources.iter().any(|s| s.id == scenario.source_id) {
            return Err(CoreError::Validation(format!(
                "project.scenarios[{i}].source_id: scenario {} references unknown source {}",
                scenario.id, scenario.source_id
            )));
        }
        if let Some(profile_id) = &scenario.profile_id
            && !project.profiles.iter().any(|p| &p.id == profile_id)
        {
            return Err(CoreError::Validation(format!(
                "project.scenarios[{i}].profile_id: scenario {} references unknown profile {profile_id}",
                scenario.id
            )));
        }
        for (j, step) in scenario.steps.iter().enumerate() {
            if !project.sources.iter().any(|s| s.id == step.source_id) {
                return Err(CoreError::Validation(format!(
                    "project.scenarios[{i}].steps[{j}].source_id: scenario {} step {} references unknown source {}",
                    scenario.id, j, step.source_id
                )));
            }
        }
        let mut seen_events: Vec<&str> = Vec::new();
        for (j, event) in scenario.events.iter().enumerate() {
            if seen_events.contains(&event.id.as_str()) {
                return Err(CoreError::Validation(format!(
                    "project.scenarios[{i}].events[{j}].id: scenario {} duplicate event id {}",
                    scenario.id, event.id
                )));
            }
            seen_events.push(&event.id);
            if !project.sources.iter().any(|s| s.id == event.source_id) {
                return Err(CoreError::Validation(format!(
                    "project.scenarios[{i}].events[{j}].source_id: scenario {} event {} references unknown source {}",
                    scenario.id, event.id, event.source_id
                )));
            }
        }
    }
    let mut seen_assertions: Vec<&str> = Vec::new();
    for (i, assertion) in project.assertions.iter().enumerate() {
        if seen_assertions.contains(&assertion.id.as_str()) {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].id: duplicate assertion id {}",
                assertion.id
            )));
        }
        seen_assertions.push(&assertion.id);
        if !project
            .scenarios
            .iter()
            .any(|s| s.id == assertion.scenario_id)
        {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].scenario_id: assertion {} references unknown scenario {}",
                assertion.id, assertion.scenario_id
            )));
        }
        if !project.variables.iter().any(|v| v.id == assertion.variable) {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].variable: assertion {} references unknown variable {}",
                assertion.id, assertion.variable
            )));
        }
        if !matches!(assertion.stat.as_str(), "percentile" | "mean") {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].stat: assertion {} has invalid stat {}",
                assertion.id, assertion.stat
            )));
        }
        if !matches!(assertion.op.as_str(), "at-least" | "at-most" | "near") {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].op: assertion {} has invalid op {}",
                assertion.id, assertion.op
            )));
        }
        if let Some(p) = assertion.percentile
            && !(0.0..=100.0).contains(&p)
        {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].percentile: assertion {} percentile {p} outside 0..100",
                assertion.id
            )));
        }
        if let Some(t) = assertion.tolerance
            && !(t.is_finite() && t >= 0.0)
        {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].tolerance: assertion {} tolerance {t} must be a non-negative finite number",
                assertion.id
            )));
        }
        if !assertion.expected.is_finite() {
            return Err(CoreError::Validation(format!(
                "project.assertions[{i}].expected: assertion {} expected must be finite",
                assertion.id
            )));
        }
    }
    Ok(serde_json::json!({
        "ok": true,
        "command": "validate",
        "project": project.id,
        "sources": project.sources.len(),
        "scenarios": project.scenarios.len(),
        "variables": project.variables.len(),
        "assertions": project.assertions.len(),
    }))
}

pub fn migrate_v1_json(text: &str) -> Result<ProjectV2> {
    Ok(migrate_v1_json_with_report(text)?.0)
}

pub fn migrate_v1_json_with_report(text: &str) -> Result<(ProjectV2, Vec<String>)> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| CoreError::Validation(format!("invalid v1 project file: {e}")))?;
    let inner = value.get("project").cloned().unwrap_or(value);
    let project = crate::simulation::project_from_value(inner)
        .map_err(|e| CoreError::Validation(e.to_string()))?;
    Ok(migrate_v1_project_with_report(&project))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lootloop_core::{EvalContext, FormulaValue, ItemPropertyValue, SeededRng, run_scenario};
    use std::collections::HashMap;

    const XP_CASE: &str = include_str!("../../../fixtures/v2/01-xp-drop.v2.json");
    const SALE_CASE: &str = include_str!("../../../fixtures/v2/02-sale-price.v2.json");
    const LOOT_CASE: &str = include_str!("../../../fixtures/v2/03-loot-table.v2.json");
    const D20_CASE: &str = include_str!("../../../fixtures/v2/04-d20-check.v2.json");
    const PITY_CASE: &str = include_str!("../../../fixtures/v2/05-pity.v2.json");
    const RPG_PRESET: &str = include_str!("../../../fixtures/v2/presets/rpg-grind.v2.json");
    const GACHA_PRESET: &str = include_str!("../../../fixtures/v2/presets/gacha-pity.v2.json");
    const LOOTER_PRESET: &str = include_str!("../../../fixtures/v2/presets/looter-shooter.v2.json");
    const PUBLIC_RPG: &str = include_str!("../../../public/presets-v2/rpg-grind.json");
    const PUBLIC_GACHA: &str = include_str!("../../../public/presets-v2/gacha-pity.json");
    const PUBLIC_LOOTER: &str = include_str!("../../../public/presets-v2/looter-shooter.json");

    #[test]
    fn all_five_worked_cases_parse() {
        for (label, text) in [
            ("xp", XP_CASE),
            ("sale", SALE_CASE),
            ("loot", LOOT_CASE),
            ("d20", D20_CASE),
            ("pity", PITY_CASE),
        ] {
            let project = parse_project_v2(text)
                .unwrap_or_else(|e| panic!("case {label} failed to parse: {e}"));
            assert!(!project.id.is_empty(), "case {label}");
        }
    }

    #[test]
    fn sale_case_property_formula_and_inputs() {
        let project = parse_project_v2(SALE_CASE).unwrap();
        let sword = &project.items[0];
        assert_eq!(
            sword.properties["sell_value"],
            ItemPropertyValue::Formula {
                formula: "round(base_price * rarity_multiplier)".to_string()
            }
        );
        assert_eq!(
            sword.properties["rarity"],
            ItemPropertyValue::Literal {
                literal: FormulaValue::Choice("rare".to_string())
            }
        );
        let ctx = EvalContext::new(project.variables.clone(), HashMap::new(), HashMap::new());
        assert_eq!(
            ctx.eval("round(base_price * rarity_multiplier)").unwrap(),
            FormulaValue::Num(375.0)
        );
    }

    #[test]
    fn xp_case_runs_from_file() {
        let project = parse_project_v2(XP_CASE).unwrap();
        let scenario = project.scenarios[0].clone();
        let mut rng = SeededRng::new(42);
        let result = run_scenario(
            &project.sources,
            &scenario,
            &project.variables,
            &project.profiles,
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 1000);
        let mean = result.final_state["xp"].as_num().unwrap() / 1000.0;
        assert!((3.5..=4.0).contains(&mean), "mean xp per attempt {mean}");
    }

    #[test]
    fn pity_case_runs_from_file() {
        let project = parse_project_v2(PITY_CASE).unwrap();
        let scenario = project.scenarios[0].clone();
        for seed in [1u64, 7, 99] {
            let mut rng = SeededRng::new(seed);
            let result = run_scenario(
                &project.sources,
                &scenario,
                &project.variables,
                &project.profiles,
                HashMap::new(),
                &mut rng,
            )
            .unwrap();
            assert!(result.attempts_done <= 20, "seed {seed}");
            assert_eq!(result.grants_total["gem"], 1.0);
        }
    }

    #[test]
    fn d20_case_runs_from_file_with_profile() {
        let project = parse_project_v2(D20_CASE).unwrap();
        let scenario = project.scenarios[0].clone();
        assert_eq!(scenario.profile_id.as_deref(), Some("novice"));
        let mut rng = SeededRng::new(7);
        let result = run_scenario(
            &project.sources,
            &scenario,
            &project.variables,
            &project.profiles,
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 100);
        let wins = result.final_state["wins"].as_num().unwrap();
        assert!((25.0..=65.0).contains(&wins), "wins {wins}");
    }

    #[test]
    fn loot_case_runs_from_file() {
        let project = parse_project_v2(LOOT_CASE).unwrap();
        let scenario = project.scenarios[0].clone();
        let mut rng = SeededRng::new(3);
        let result = run_scenario(
            &project.sources,
            &scenario,
            &project.variables,
            &project.profiles,
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 100);
        let granted: f64 = result.grants_total.values().sum();
        assert!(granted >= 100.0, "total granted {granted}");
    }

    #[test]
    fn d20_case_exact_probability_from_file() {
        let project = parse_project_v2(D20_CASE).unwrap();
        let scenario = project.scenarios[0].clone();
        let inputs = lootloop_core::merged_inputs(&scenario, &project.profiles).unwrap();
        let ctx = EvalContext::new(project.variables.clone(), inputs, HashMap::new());
        let p = lootloop_core::exact_source_success_probability(
            &project.sources,
            &scenario.source_id,
            &project.variables,
            &ctx,
        )
        .unwrap();
        assert!((p - 0.45).abs() < 1e-12, "p {p}");
    }

    #[test]
    fn rpg_preset_runs_from_file() {
        let project = parse_project_v2(RPG_PRESET).unwrap();
        let curves = lootloop_core::curves_map(&project.curves).unwrap();
        let scenario = project.scenarios[0].clone();
        let mut rng = SeededRng::new(11);
        let result = run_scenario(
            &project.sources,
            &scenario,
            &project.variables,
            &project.profiles,
            curves.clone(),
            &mut rng,
        )
        .unwrap();
        assert!(
            result.attempts_done < 500,
            "attempts {}",
            result.attempts_done
        );
        assert!(result.final_state["xp"].as_num().unwrap() >= 300.0);
        assert!(result.final_state["gold"].as_num().unwrap() > 0.0);
        assert_eq!(result.stopped_by.as_deref(), Some("level_reached:xp"));
        assert_eq!(result.samples.len() as u64, result.attempts_done);
        assert!(
            lootloop_core::check_mean(
                &result.samples,
                lootloop_core::Comparison::AtLeast,
                150.0,
                0.0,
            )
            .passed
        );

        let inputs = lootloop_core::merged_inputs(&scenario, &project.profiles).unwrap();
        let ctx = EvalContext::new(project.variables.clone(), inputs, curves);
        assert_eq!(ctx.eval("xp_needed").unwrap(), FormulaValue::Num(100.0));
        assert_eq!(
            lootloop_core::attempts_to_first(&result.samples, 300.0),
            Some(result.attempts_done)
        );

        let shop = project
            .scenarios
            .iter()
            .find(|s| s.id == "shop-run")
            .unwrap()
            .clone();
        let mut rng = SeededRng::new(1);
        let shop_result = run_scenario(
            &project.sources,
            &shop,
            &project.variables,
            &project.profiles,
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(shop_result.attempts_done, 10);
        assert_eq!(shop_result.grants_total["potion"], 2.0);
        assert_eq!(shop_result.final_state["gold"].as_num().unwrap(), 20.0);
    }

    #[test]
    fn gacha_preset_hard_pity_bounds_first_drop() {
        let project = parse_project_v2(GACHA_PRESET).unwrap();
        let scenario = project.scenarios[0].clone();
        for seed in [1u64, 5, 42, 777] {
            let mut rng = SeededRng::new(seed);
            let result = run_scenario(
                &project.sources,
                &scenario,
                &project.variables,
                &project.profiles,
                HashMap::new(),
                &mut rng,
            )
            .unwrap();
            assert!(
                result.attempts_done <= 101,
                "seed {seed}: {}",
                result.attempts_done
            );
            assert_eq!(result.grants_total["featured-weapon"], 1.0);
            assert_eq!(
                result.final_state["gems_spent"].as_num().unwrap(),
                result.attempts_done as f64 * 160.0
            );
            assert_eq!(
                result.final_state["pulls"].as_num().unwrap(),
                result.attempts_done as f64
            );
        }
    }

    #[test]
    fn looter_preset_runs_all_scenarios_from_file() {
        let project = parse_project_v2(LOOTER_PRESET).unwrap();
        lootloop_core::validate_sources(&project.sources).unwrap();

        let raid = project.scenarios[0].clone();
        let mut rng = SeededRng::new(5);
        let result = run_scenario(
            &project.sources,
            &raid,
            &project.variables,
            &project.profiles,
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 200);
        assert!(result.grants_total["ammo"] > 0.0);
        assert_eq!(result.final_state["ammo_spent"].as_num().unwrap(), 5000.0);

        let headshots = project.scenarios[2].clone();
        let mut rng = SeededRng::new(5);
        let result = run_scenario(
            &project.sources,
            &headshots,
            &project.variables,
            &project.profiles,
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        let kills = result.final_state["kills"].as_num().unwrap();
        assert!((40.0..=80.0).contains(&kills), "kills {kills}");
    }

    #[test]
    fn scenario_report_combines_exact_and_simulation() {
        let project = parse_project_v2(D20_CASE).unwrap();
        let report = scenario_report(&project, &project.scenarios[0], 7).unwrap();
        assert_eq!(report["scenario"], "checks");
        assert_eq!(report["exact"]["exact_success_probability"], 0.45);
        assert_eq!(report["exact"]["exact_expected_roll_value"], 13.5);
        assert!(report["exact"]["expected_attempts_unsupported"].is_string());
        assert_eq!(report["attempts_done"], 100);

        let project = parse_project_v2(PITY_CASE).unwrap();
        let report = scenario_report(&project, &project.scenarios[0], 7).unwrap();
        assert!(report["exact"]["unsupported"].is_string());
        assert!(report["exact"]["expected_roll_value_unsupported"].is_string());
        assert_eq!(report["grants_total"]["gem"], 1.0);

        let project = parse_project_v2(XP_CASE).unwrap();
        let report = scenario_report(&project, &project.scenarios[0], 42).unwrap();
        assert_eq!(report["exact"]["exact_expected_attempts"], 4.0);
        assert_eq!(report["exact"]["exact_success_probability"], 0.25);
    }

    #[test]
    fn exact_agrees_with_simulation_within_mc_band() {
        const N: f64 = 20_000.0;
        let band = |p: f64| (4.0 * (p * (1.0 - p) / N).sqrt()).max(0.005);

        let mut project = parse_project_v2(D20_CASE).unwrap();
        project.scenarios[0].attempts = Some(FormulaOrValue::literal(N));
        let report = scenario_report(&project, &project.scenarios[0], 7).unwrap();
        let p = report["exact"]["exact_success_probability"]
            .as_f64()
            .unwrap();
        let wins = report["final_state"]["wins"].as_f64().unwrap();
        let simulated = wins / N;
        assert!(
            (simulated - p).abs() <= band(p),
            "d20: simulated {simulated} vs exact {p} outside band {}",
            band(p)
        );

        let mut project = parse_project_v2(LOOT_CASE).unwrap();
        project.scenarios[0].attempts = Some(FormulaOrValue::literal(N));
        let report = scenario_report(&project, &project.scenarios[0], 7).unwrap();
        let p = exact_table_item_probability_for_test(&project);
        let simulated = report["grants_total"]["sword"].as_f64().unwrap_or(0.0) / N;
        assert!(
            (simulated - p).abs() <= band(p),
            "loot sword: simulated {simulated} vs exact {p} outside band {}",
            band(p)
        );
    }

    fn exact_table_item_probability_for_test(project: &ProjectV2) -> f64 {
        let ctx = EvalContext::new(project.variables.clone(), HashMap::new(), HashMap::new());
        lootloop_core::exact_table_item_probability(
            &project.sources,
            &project.sources[0].id,
            "sword",
            &project.variables,
            &ctx,
        )
        .unwrap()
    }

    #[test]
    fn v1_fixture_migrates_to_valid_v2() {
        const V1_BOSS: &str = include_str!("../../../fixtures/v1/classic-boss-weighted.json");
        let project = migrate_v1_json(V1_BOSS).unwrap();
        assert_eq!(project.sources.len(), 1);
        assert_eq!(project.sources[0].kind, SourceKind::WeightedSingle);
        let sword = project.sources[0]
            .outcomes
            .iter()
            .find(|o| o.id == "sword-drop")
            .unwrap();
        assert_eq!(sword.item_id.as_deref(), Some("sword"));
        assert_eq!(sword.weight, Some(FormulaOrValue::literal(1.0)));
        assert!(
            project
                .variables
                .iter()
                .all(|v| lootloop_core::is_valid_identifier(&v.id))
        );
        assert!(project.variables.iter().any(|v| v.id == "player_level"));
        assert!(!project.sources[0].name.is_empty());
        let (_, warnings) = migrate_v1_json_with_report(V1_BOSS).unwrap();
        assert!(
            warnings.iter().any(|w| w.contains("renamed")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("season")),
            "{warnings:?}"
        );
        let season = project.variables.iter().find(|v| v.id == "season").unwrap();
        assert_eq!(season.kind, VarKind::Choice);
        assert_eq!(season.options, vec!["winter".to_string()]);

        let envelope = serde_json::json!({
            "schema_version": 2,
            "project": serde_json::to_value(&project).unwrap(),
        });
        let reparsed = parse_project_v2(&envelope.to_string()).unwrap();
        assert_eq!(reparsed.id, project.id);
        assert!(!serde_json::to_string(&reparsed).unwrap().contains(":null"));
        lootloop_core::validate_sources(&reparsed.sources).unwrap();

        let scenario = reparsed.scenarios[0].clone();
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &reparsed.sources,
            &scenario,
            &reparsed.variables,
            &reparsed.profiles,
            std::collections::HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 100);
        assert!(result.grants_total["gold-coin"] > 0.0);
    }

    #[test]
    fn public_preset_copies_match_fixtures() {
        for (fixture, public) in [
            (RPG_PRESET, PUBLIC_RPG),
            (GACHA_PRESET, PUBLIC_GACHA),
            (LOOTER_PRESET, PUBLIC_LOOTER),
        ] {
            let expected = parse_project_v2(fixture).unwrap();
            let actual = parse_project_v2(public).unwrap();
            assert_eq!(actual.id, expected.id);
            assert_eq!(actual.sources.len(), expected.sources.len());
            assert_eq!(actual.scenarios.len(), expected.scenarios.len());
        }
    }

    #[test]
    fn scenario_report_multi_aggregates_runs() {
        let project = parse_project_v2(PITY_CASE).unwrap();
        let report = scenario_report_multi(&project, &project.scenarios[0], 10, 3).unwrap();
        assert_eq!(report["runs"], 3);
        assert_eq!(report["mean_grants_total"]["gem"], 1.0);
        assert_eq!(report["results"].as_array().unwrap().len(), 3);
        assert!(report["exact"]["unsupported"].is_string());
        assert!(scenario_report_multi(&project, &project.scenarios[0], 10, 0).is_err());
    }

    #[test]
    fn scenario_report_cancellable_honours_preset_flag() {
        let project = parse_project_v2(XP_CASE).unwrap();
        let flag = std::sync::atomic::AtomicBool::new(true);
        let result = scenario_report_cancellable(&project, &project.scenarios[0], 42, &flag);
        assert!(matches!(result, Err(CoreError::Cancelled)));
    }

    #[test]
    fn scenario_report_multi_cancellable_honours_preset_flag() {
        let project = parse_project_v2(PITY_CASE).unwrap();
        let flag = std::sync::atomic::AtomicBool::new(true);
        let result =
            scenario_report_multi_cancellable(&project, &project.scenarios[0], 10, 3, &flag);
        assert!(matches!(result, Err(CoreError::Cancelled)));
    }

    #[test]
    fn preset_assertions_all_pass() {
        for (label, text) in [
            ("rpg", RPG_PRESET),
            ("gacha", GACHA_PRESET),
            ("looter", LOOTER_PRESET),
        ] {
            let project = parse_project_v2(text).unwrap();
            assert!(!project.assertions.is_empty(), "{label} has assertions");
            let rows = run_preset_assertions(&project, 42).unwrap();
            assert!(
                rows.iter().all(|row| row["passed"].as_bool() == Some(true)),
                "{label}: {rows:?}"
            );
        }
    }

    #[test]
    fn solve_finds_rate_for_target_mean_hits() {
        let text = r#"{
          "schema_version": 2,
          "project": {
            "id": "solve-test", "name": "Solve", "items": [], "categories": [],
            "variables": [
              {"id": "rate", "name": "Rate", "label": "Rate", "role": "input", "kind": "number", "default": 0.1},
              {"id": "hits", "name": "Hits", "label": "Hits", "role": "state", "kind": "number", "default": 0}
            ],
            "curves": [],
            "sources": [
              {"id": "roll", "name": "Roll", "kind": "chance", "probability": "rate",
               "outcomes": [{"id": "hit", "enabled": true, "condition": "success",
                 "effects": [{"type": "add", "variable": "hits", "value": 1}]}]}
            ],
            "profiles": [],
            "scenarios": [
              {"id": "run", "name": "Run", "source_id": "roll", "attempts": 200,
               "track_variable": "hits", "stop_conditions": []}
            ],
            "assertions": []
          }
        }"#;
        let project = parse_project_v2(text).unwrap();
        let solved = solve_for_target(
            &project,
            &project.scenarios[0],
            "rate",
            "hits",
            0.0,
            1.0,
            30.0,
            None,
            7,
            1.5,
            40,
        )
        .unwrap();
        assert_eq!(solved["within_tolerance"], serde_json::json!(true));
        let value = solved["value"].as_f64().unwrap();
        assert!((0.2..=0.4).contains(&value), "value {value}");
        assert!(solved["evaluations"].as_u64().unwrap() >= 3);
        let unbracketed = solve_for_target(
            &project,
            &project.scenarios[0],
            "rate",
            "hits",
            0.0,
            1.0,
            10_000.0,
            None,
            7,
            1.5,
            40,
        );
        assert!(unbracketed.is_err());
    }

    #[test]
    fn pareto_frontier_finds_dominating_corner() {
        let text = r#"{
          "schema_version": 2,
          "project": {
            "id": "pareto-test", "name": "Pareto", "items": [], "categories": [],
            "variables": [
              {"id": "rate", "name": "Rate", "label": "Rate", "role": "input", "kind": "number", "default": 0},
              {"id": "bonus", "name": "Bonus", "label": "Bonus", "role": "input", "kind": "number", "default": 0},
              {"id": "hits", "name": "Hits", "label": "Hits", "role": "state", "kind": "number", "default": 0},
              {"id": "score", "name": "Score", "label": "Score", "role": "state", "kind": "number", "default": 0}
            ],
            "curves": [],
            "sources": [
              {"id": "roll", "name": "Roll", "kind": "chance", "probability": "rate",
               "outcomes": [{"id": "hit", "enabled": true, "condition": "success",
                 "effects": [{"type": "add", "variable": "hits", "value": 1},
                             {"type": "add", "variable": "score", "value": "bonus"}]}]}
            ],
            "profiles": [],
            "scenarios": [
              {"id": "run", "name": "Run", "source_id": "roll", "attempts": 50,
               "track_variable": "hits", "stop_conditions": []}
            ],
            "assertions": []
          }
        }"#;
        let project = parse_project_v2(text).unwrap();
        let result = pareto_frontier(
            &project,
            &project.scenarios[0],
            "rate",
            &[0.0, 1.0],
            "bonus",
            &[0.0, 10.0],
            "hits",
            "score",
            false,
            false,
            None,
            7,
        )
        .unwrap();
        let frontier = result["frontier"].as_array().unwrap();
        assert_eq!(frontier.len(), 1, "frontier: {result}");
        let point = &result["points"][frontier[0].as_u64().unwrap() as usize];
        assert_eq!(point["values"]["rate"], serde_json::json!(1.0));
        assert_eq!(point["values"]["bonus"], serde_json::json!(10.0));

        let minimized = pareto_frontier(
            &project,
            &project.scenarios[0],
            "rate",
            &[0.0, 1.0],
            "bonus",
            &[0.0, 10.0],
            "hits",
            "score",
            true,
            true,
            None,
            7,
        )
        .unwrap();
        let frontier = minimized["frontier"].as_array().unwrap();
        assert_eq!(frontier.len(), 2, "min frontier: {minimized}");
        let point = &minimized["points"][frontier[0].as_u64().unwrap() as usize];
        assert_eq!(point["values"]["rate"], serde_json::json!(0.0));
        assert_eq!(point["values"]["bonus"], serde_json::json!(0.0));
    }

    #[test]
    fn run_until_stable_reports_reason() {
        let text = r#"{
          "schema_version": 2,
          "project": {
            "id": "stable-test", "name": "Stable", "items": [], "categories": [],
            "variables": [
              {"id": "hits", "name": "Hits", "label": "Hits", "role": "state", "kind": "number", "default": 0}
            ],
            "curves": [],
            "sources": [
              {"id": "roll", "name": "Roll", "kind": "chance", "probability": 0.5,
               "outcomes": [{"id": "hit", "enabled": true, "condition": "success",
                 "effects": [{"type": "add", "variable": "hits", "value": 1}]}]}
            ],
            "profiles": [],
            "scenarios": [
              {"id": "run", "name": "Run", "source_id": "roll", "attempts": 20,
               "track_variable": "hits", "stop_conditions": []}
            ],
            "assertions": []
          }
        }"#;
        let project = parse_project_v2(text).unwrap();
        let stable =
            run_until_stable(&project, &project.scenarios[0], "hits", 2, 50, 10.0, 7).unwrap();
        assert_eq!(stable["stable"], serde_json::json!(true));
        assert_eq!(stable["reason"], serde_json::json!("stable"));
        let exhausted =
            run_until_stable(&project, &project.scenarios[0], "hits", 2, 3, 0.0001, 7).unwrap();
        assert_eq!(exhausted["stable"], serde_json::json!(false));
        assert_eq!(exhausted["reason"], serde_json::json!("max_runs"));
        assert_eq!(exhausted["runs"], serde_json::json!(3));
    }

    #[test]
    fn rare_event_estimate_reports_wilson_interval() {
        let text = r#"{
          "schema_version": 2,
          "project": {
            "id": "rare-test", "name": "Rare", "items": [], "categories": [],
            "variables": [
              {"id": "hits", "name": "Hits", "label": "Hits", "role": "state", "kind": "number", "default": 0}
            ],
            "curves": [],
            "sources": [
              {"id": "roll", "name": "Roll", "kind": "chance", "probability": 0.5,
               "outcomes": [{"id": "hit", "enabled": true, "condition": "success",
                 "effects": [{"type": "add", "variable": "hits", "value": 1}]}]}
            ],
            "profiles": [],
            "scenarios": [
              {"id": "run", "name": "Run", "source_id": "roll", "attempts": 1,
               "stop_conditions": []}
            ],
            "assertions": []
          }
        }"#;
        let project = parse_project_v2(text).unwrap();
        let estimate =
            rare_event_estimate(&project, &project.scenarios[0], "hits", 1.0, 400, 7).unwrap();
        assert_eq!(estimate["trials"], serde_json::json!(400));
        let rate = estimate["rate"].as_f64().unwrap();
        assert!((0.4..=0.6).contains(&rate), "rate {rate}");
        let wilson = estimate["wilson95"].as_array().unwrap();
        assert!(wilson[0].as_f64().unwrap() < 0.5 && wilson[1].as_f64().unwrap() > 0.5);
    }

    #[test]
    fn pareto_all_infeasible_has_empty_frontier() {
        let text = r#"{
          "schema_version": 2,
          "project": {
            "id": "pareto-inf", "name": "ParetoInf", "items": [], "categories": [],
            "variables": [
              {"id": "a", "name": "A", "label": "A", "role": "input", "kind": "number", "default": 0},
              {"id": "b", "name": "B", "label": "B", "role": "input", "kind": "number", "default": 0},
              {"id": "x", "name": "X", "label": "X", "role": "state", "kind": "number", "default": 0},
              {"id": "y", "name": "Y", "label": "Y", "role": "state", "kind": "number", "default": 0}
            ],
            "curves": [],
            "sources": [
              {"id": "roll", "name": "Roll", "kind": "chance", "probability": 1,
               "outcomes": [{"id": "o", "enabled": true, "condition": "success",
                 "effects": [{"type": "add", "variable": "x", "value": "a"},
                             {"type": "add", "variable": "y", "value": "b"}]}]}
            ],
            "profiles": [],
            "scenarios": [
              {"id": "run", "name": "Run", "source_id": "roll", "attempts": 2,
               "track_variable": "x", "stop_conditions": []}
            ],
            "assertions": []
          }
        }"#;
        let project = parse_project_v2(text).unwrap();
        let result = pareto_frontier(
            &project,
            &project.scenarios[0],
            "a",
            &[1.0],
            "b",
            &[2.0],
            "x",
            "y",
            false,
            false,
            Some(-100.0),
            7,
        )
        .unwrap();
        assert_eq!(result["frontier"].as_array().unwrap().len(), 0);
        assert_eq!(result["points"][0]["feasible"], serde_json::json!(false));
    }

    #[test]
    fn external_multi_location_scenario_validates_and_runs() {
        const EXTERNAL: &str =
            include_str!("../../../benchmarks/external-validation/multi-location.v2.json");
        let project = parse_project_v2(EXTERNAL).unwrap();
        assert!(validate_project_v2(&project).is_ok());
        let report = scenario_report(&project, &project.scenarios[0], 42).unwrap();
        assert!(report["final_state"]["cash"].as_f64().is_some());
        assert!(report["final_state"]["served"].as_f64().unwrap() > 0.0);

        let mut broken_ref = project.clone();
        broken_ref.entity_instances[2].values.insert(
            "loc".to_string(),
            lootloop_core::FormulaValue::Choice("nowhere".to_string()),
        );
        assert!(validate_project_v2(&broken_ref).is_err());

        let mut insolvent = project.clone();
        for variable in insolvent.variables.iter_mut() {
            if variable.id == "cash" {
                variable.default = Some(lootloop_core::FormulaValue::Num(-5000.0));
            }
        }
        let error = scenario_report(&insolvent, &insolvent.scenarios[0], 42)
            .unwrap_err()
            .to_string();
        assert!(error.contains("solvent"), "error: {error}");

        let curves = curves_map(&project.curves).unwrap();
        let entities = project_entity_instances(&project);
        let rows = lootloop_core::run_sweep_with_entities(
            &project.sources,
            &project.scenarios[0],
            &project.variables,
            &project.profiles,
            curves,
            &lootloop_core::SweepSpec {
                variable: "price_multiplier".to_string(),
                values: vec![
                    lootloop_core::FormulaValue::Num(0.9),
                    lootloop_core::FormulaValue::Num(1.15),
                ],
                base_seed: 42,
            },
            entities,
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn classify_levels_are_honest() {
        let project = parse_project_v2(RPG_PRESET).unwrap();
        let classified = classify_project(&project).unwrap();
        let levels = &classified["levels"];
        assert_eq!(levels["FORMULA_VALID"]["passed"], serde_json::json!(true));
        assert_eq!(levels["MODEL_VALID"]["passed"], serde_json::json!(true));
        assert_eq!(levels["CONFIG_VALID"]["passed"], serde_json::json!(true));
        assert_eq!(
            levels["STATE_TRANSITIONS_VALID"]["passed"],
            serde_json::json!(true)
        );
        assert_eq!(
            levels["SCENARIO_VERIFIED"]["passed"],
            serde_json::json!(true)
        );
        assert_eq!(
            levels["BALANCE_CERTIFIED"]["passed"],
            serde_json::json!(false)
        );

        let mut contracted = project.clone();
        contracted.subsystems.push(lootloop_core::SubsystemDef {
            id: "grind-sub".to_string(),
            scenario_id: "grind".to_string(),
            requires: vec!["level".to_string()],
            outputs: vec!["xp".to_string()],
        });
        let classified = classify_project(&contracted).unwrap();
        assert_eq!(
            classified["levels"]["CONTRACTS_VALID"]["passed"],
            serde_json::json!(true)
        );
        contracted.subsystems[0].outputs = vec!["nope".to_string()];
        let classified = classify_project(&contracted).unwrap();
        assert_eq!(
            classified["levels"]["CONTRACTS_VALID"]["passed"],
            serde_json::json!(false)
        );
        contracted.subsystems[0].outputs = vec![];
        contracted.subsystems[0].requires = vec!["xp".to_string()];
        let classified = classify_project(&contracted).unwrap();
        assert_eq!(
            classified["levels"]["CONTRACTS_VALID"]["passed"],
            serde_json::json!(false)
        );

        let mut broken = project.clone();
        broken.variables[0].formula = Some("missing_var + 1".to_string());
        broken.variables[0].role = lootloop_core::VarRole::Derived;
        let classified = classify_project(&broken).unwrap();
        assert_eq!(
            classified["levels"]["FORMULA_VALID"]["passed"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn entities_aggregate_through_report() {
        let text = r#"{
          "schema_version": 2,
          "project": {
            "id": "entities-test", "name": "Entities", "items": [], "categories": [],
            "variables": [
              {"id": "total_spending", "name": "Total", "label": "Total", "role": "derived",
               "kind": "number",
               "aggregate": {"entity": "customer", "property": "spending", "op": "sum"}}
            ],
            "curves": [],
            "sources": [
              {"id": "tick", "name": "Tick", "kind": "chance", "probability": 1, "outcomes": []}
            ],
            "profiles": [],
            "scenarios": [
              {"id": "measure", "name": "Measure", "source_id": "tick", "attempts": 1,
               "track_variable": "total_spending", "stop_conditions": []}
            ],
            "assertions": [],
            "entity_defs": [
              {"id": "customer", "name": "Customer", "properties": [
                {"id": "spending", "kind": "number", "default": 0},
                {"id": "active", "kind": "boolean", "default": true}
              ]}
            ],
            "entity_instances": [
              {"id": "c1", "def_id": "customer", "values": {"spending": 10}},
              {"id": "c2", "def_id": "customer", "values": {"spending": 20, "active": false}},
              {"id": "c3", "def_id": "customer", "values": {"spending": 5}}
            ]
          }
        }"#;
        let project = parse_project_v2(text).unwrap();
        assert!(validate_project_v2(&project).is_ok());
        let report = scenario_report(&project, &project.scenarios[0], 1).unwrap();
        assert_eq!(report["samples"]["mean"], serde_json::json!(35.0));
        let mut broken = project.clone();
        broken.entity_instances[0].def_id = "nope".to_string();
        assert!(validate_project_v2(&broken).is_err());
    }

    #[test]
    fn validate_rejects_bad_preset_assertions() {
        let good = parse_project_v2(RPG_PRESET).unwrap();
        assert!(validate_project_v2(&good).is_ok());
        for mutate in [
            |a: &mut lootloop_core::PresetAssertion| a.scenario_id = "nope".to_string(),
            |a: &mut lootloop_core::PresetAssertion| a.variable = "nope".to_string(),
            |a: &mut lootloop_core::PresetAssertion| a.op = "equals".to_string(),
            |a: &mut lootloop_core::PresetAssertion| a.stat = "median".to_string(),
            |a: &mut lootloop_core::PresetAssertion| a.percentile = Some(101.0),
            |a: &mut lootloop_core::PresetAssertion| a.tolerance = Some(-1.0),
        ] {
            let mut bad = good.clone();
            mutate(&mut bad.assertions[0]);
            assert!(
                validate_project_v2(&bad).is_err(),
                "bad assertion accepted: {:?}",
                bad.assertions[0]
            );
        }
        let mut dup = good.clone();
        dup.assertions.push(dup.assertions[0].clone());
        assert!(validate_project_v2(&dup).is_err());
        let mut bad_path = good.clone();
        bad_path.assertions[0].variable = "nope".to_string();
        let err = validate_project_v2(&bad_path).unwrap_err().to_string();
        assert!(
            err.contains("project.assertions[0].variable"),
            "error names the field path: {err}"
        );
        let mut bad_scenario = good.clone();
        bad_scenario.scenarios[0].source_id = "nope".to_string();
        let err = validate_project_v2(&bad_scenario).unwrap_err().to_string();
        assert!(
            err.contains("project.scenarios[0].source_id"),
            "error names the field path: {err}"
        );
    }

    #[test]
    fn wrong_schema_version_rejected() {
        assert!(parse_project_v2("{\"schema_version\":1,\"project\":{}}").is_err());
        assert!(parse_project_v2("not json").is_err());
    }
}
