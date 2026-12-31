use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::formula::Value;
use crate::model_v2::ProfileDef;
use crate::rng::SeededRng;
use crate::sources::{AttemptRun, SourceDef, apply_effect, attempt_source};
use crate::variables::{EvalContext, FormulaOrValue, UpdateTrigger, VarRole, VariableDef};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StopCondition {
    Attempts {
        count: FormulaOrValue,
    },
    LevelReached {
        variable: String,
        value: FormulaOrValue,
    },
    ItemObtained {
        item: String,
        quantity: FormulaOrValue,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScenarioDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub inputs: HashMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts_per_hour: Option<FormulaOrValue>,
    #[serde(default)]
    pub stop_conditions: Vec<StopCondition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_variable: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ActivityStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_step: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ScheduledEventDef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub track_events: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invariants: Vec<InvariantDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track_variables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_domain: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvariantDef {
    pub id: String,
    pub condition: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceEntry {
    pub attempt: u64,
    pub source_id: String,
    pub success: bool,
    pub skipped: bool,
    pub grants: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduledEventDef {
    pub id: String,
    pub at: FormulaOrValue,
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_fires: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunResult {
    pub attempts_done: u64,
    pub grants_total: std::collections::BTreeMap<String, f64>,
    pub inventory: std::collections::BTreeMap<String, f64>,
    pub trace: Vec<TraceEntry>,
    pub final_state: std::collections::BTreeMap<String, Value>,
    pub stopped_by: Option<String>,
    pub samples: Vec<f64>,
    pub samples_multi: std::collections::BTreeMap<String, Vec<f64>>,
    pub streams_used: Vec<String>,
}

pub fn validate_effect_targets(
    defs: &[VariableDef],
    sources: &[crate::sources::SourceDef],
    scenario_id: &str,
) -> Result<()> {
    fn check(
        effect: &crate::sources::Effect,
        defs: &[VariableDef],
        scenario_id: &str,
    ) -> Result<()> {
        let variable = match effect {
            crate::sources::Effect::Add { variable, .. }
            | crate::sources::Effect::Subtract { variable, .. }
            | crate::sources::Effect::Multiply { variable, .. }
            | crate::sources::Effect::Set { variable, .. }
            | crate::sources::Effect::SellItem { variable, .. }
            | crate::sources::Effect::SellAllItems { variable, .. } => variable,
            crate::sources::Effect::Transfer { from, to, .. } => {
                for endpoint in [from, to] {
                    match defs.iter().find(|d| &d.id == endpoint) {
                        Some(def) if def.role == VarRole::State => {}
                        _ => {
                            return Err(validation(
                                scenario_id,
                                format!("transfer endpoint {endpoint} is not a state variable"),
                            ));
                        }
                    }
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        match defs.iter().find(|d| &d.id == variable) {
            Some(def) if def.role == VarRole::State => Ok(()),
            _ => Err(validation(
                scenario_id,
                format!("effect target {variable} is not a state variable"),
            )),
        }
    }
    for source in sources {
        for outcome in &source.outcomes {
            for effect in &outcome.effects {
                check(effect, defs, scenario_id)?;
            }
        }
    }
    for def in defs {
        for update in &def.updates {
            if matches!(update.effect, crate::sources::Effect::TriggerSource { .. }) {
                return Err(validation(
                    scenario_id,
                    format!("state update on {} must not trigger a source", def.id),
                ));
            }
            check(&update.effect, defs, scenario_id)?;
        }
    }
    Ok(())
}

fn validation(scenario_id: &str, message: String) -> CoreError {
    CoreError::Validation(format!("scenario {scenario_id}: {message}"))
}

pub fn merged_inputs(
    scenario: &ScenarioDef,
    profiles: &[ProfileDef],
) -> Result<HashMap<String, Value>> {
    let mut inputs: HashMap<String, Value> = HashMap::new();
    if let Some(profile_id) = &scenario.profile_id {
        let profile = profiles
            .iter()
            .find(|p| &p.id == profile_id)
            .ok_or_else(|| validation(&scenario.id, format!("unknown profile {profile_id}")))?;
        inputs.extend(profile.inputs.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    inputs.extend(scenario.inputs.iter().map(|(k, v)| (k.clone(), v.clone())));
    Ok(inputs)
}

pub fn run_scenario(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
) -> Result<RunResult> {
    run_scenario_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        rng,
        RunInnerOptions::default(),
    )
}

pub fn run_scenario_cancellable(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<RunResult> {
    run_scenario_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        rng,
        RunInnerOptions {
            cancel: Some(cancel),
            initial_state: None,
            initial_inventory: None,
            cancel_partial: false,
            entities: None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_scenario_with_entities(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    entities: crate::variables::SharedEntities,
    rng: &mut SeededRng,
) -> Result<RunResult> {
    run_scenario_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        rng,
        RunInnerOptions {
            cancel: None,
            initial_state: None,
            initial_inventory: None,
            cancel_partial: false,
            entities: Some(entities),
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_scenario_cancellable_with_entities(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
    cancel: &std::sync::atomic::AtomicBool,
    entities: crate::variables::SharedEntities,
) -> Result<RunResult> {
    run_scenario_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        rng,
        RunInnerOptions {
            cancel: Some(cancel),
            initial_state: None,
            initial_inventory: None,
            cancel_partial: false,
            entities: Some(entities),
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_scenario_cancellable_partial_with_entities(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
    cancel: &std::sync::atomic::AtomicBool,
    entities: crate::variables::SharedEntities,
) -> Result<RunResult> {
    run_scenario_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        rng,
        RunInnerOptions {
            cancel: Some(cancel),
            initial_state: None,
            initial_inventory: None,
            cancel_partial: true,
            entities: Some(entities),
        },
    )
}

pub fn run_scenario_cancellable_partial(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<RunResult> {
    run_scenario_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        rng,
        RunInnerOptions {
            cancel: Some(cancel),
            initial_state: None,
            initial_inventory: None,
            cancel_partial: true,
            entities: None,
        },
    )
}

#[derive(Default)]
struct RunInnerOptions<'a> {
    cancel: Option<&'a std::sync::atomic::AtomicBool>,
    initial_state: Option<HashMap<String, Value>>,
    initial_inventory: Option<std::collections::BTreeMap<String, f64>>,
    cancel_partial: bool,
    entities: Option<crate::variables::SharedEntities>,
}

fn run_scenario_inner(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
    options: RunInnerOptions,
) -> Result<RunResult> {
    let cancel = options.cancel;
    if !scenario.steps.is_empty() && options.initial_state.is_none() {
        let results = run_activity_sequence_inner(
            sources,
            scenario,
            &scenario.steps.clone(),
            defs,
            profiles,
            curves,
            options.entities.clone(),
            rng,
        )?;
        let mut attempts_done = 0u64;
        let mut grants_total: std::collections::BTreeMap<String, f64> =
            std::collections::BTreeMap::new();
        let mut samples = Vec::new();
        let mut final_state = std::collections::BTreeMap::new();
        let mut inventory = std::collections::BTreeMap::new();
        let mut trace: Vec<TraceEntry> = Vec::new();
        let mut samples_multi: std::collections::BTreeMap<String, Vec<f64>> =
            std::collections::BTreeMap::new();
        let mut streams_used: Vec<String> = Vec::new();
        for result in results {
            trace.extend(result.trace.clone());
            for (name, series) in &result.samples_multi {
                samples_multi
                    .entry(name.clone())
                    .or_default()
                    .extend(series.iter().copied());
            }
            for name in &result.streams_used {
                if !streams_used.contains(name) {
                    streams_used.push(name.clone());
                }
            }
            attempts_done += result.attempts_done;
            for (item, quantity) in &result.grants_total {
                *grants_total.entry(item.clone()).or_insert(0.0) += quantity;
            }
            samples.extend(result.samples);
            inventory = result.inventory.clone();
            final_state = result.final_state;
            if let Some(flag) = cancel
                && flag.load(std::sync::atomic::Ordering::Relaxed)
            {
                if options.cancel_partial {
                    return Ok(RunResult {
                        attempts_done,
                        grants_total,
                        inventory,
                        trace,
                        final_state,
                        stopped_by: Some("cancelled".to_string()),
                        samples,
                        samples_multi,
                        streams_used,
                    });
                }
                return Err(CoreError::Cancelled);
            }
        }
        return Ok(RunResult {
            attempts_done,
            grants_total,
            inventory,
            trace,
            final_state,
            stopped_by: None,
            samples,
            samples_multi,
            streams_used,
        });
    }
    let inputs = merged_inputs(scenario, profiles)?;
    let scheduler_rc =
        std::rc::Rc::new(std::cell::RefCell::new(crate::scheduler::Scheduler::new()));
    let run_entities = match &options.entities {
        Some(rc) => crate::variables::shared_entities(rc.borrow().clone()),
        None => crate::variables::shared_entities(crate::variables::EntityRuntime::default()),
    };
    let ctx = EvalContext::new(defs.to_vec(), inputs, curves)
        .with_entities_shared(run_entities)
        .with_scheduler(scheduler_rc.clone());
    ctx.validate()
        .map_err(|e| validation(&scenario.id, e.to_string()))?;
    crate::sources::validate_sources(sources)
        .map_err(|e| validation(&scenario.id, e.to_string()))?;
    validate_effect_targets(defs, sources, &scenario.id)?;

    let resolve_num = |field: &FormulaOrValue, name: &str| -> Result<f64> {
        match field {
            FormulaOrValue::Literal(v) => Ok(*v),
            FormulaOrValue::Formula(text) => {
                let evaluated = ctx
                    .eval_dynamic(text, &HashMap::new(), &HashMap::new())
                    .map_err(|e| validation(&scenario.id, e.to_string()))?;
                evaluated.as_num().ok_or_else(|| {
                    validation(&scenario.id, format!("{name} did not evaluate to a number"))
                })
            }
        }
    };
    let mut duration: Option<u64> = None;
    if let Some(field) = &scenario.attempts {
        let value = resolve_num(field, "attempts")?;
        if !value.is_finite() || value.fract() != 0.0 || value < 0.0 || value > u64::MAX as f64 {
            return Err(validation(
                &scenario.id,
                format!("attempts value {value} is not a non-negative integer"),
            ));
        }
        duration = Some(value as u64);
    }
    if let (Some(hours), Some(attempts_per_hour)) = (&scenario.hours, &scenario.attempts_per_hour) {
        let product =
            resolve_num(hours, "hours")? * resolve_num(attempts_per_hour, "attempts_per_hour")?;
        if !product.is_finite() || product < 0.0 || product.fract() != 0.0 {
            return Err(validation(
                &scenario.id,
                format!("hours * attempts_per_hour = {product} is not a non-negative integer"),
            ));
        }
        let by_hours = product as u64;
        duration = Some(match duration {
            Some(d) => d.min(by_hours),
            None => by_hours,
        });
    }
    for stop in &scenario.stop_conditions {
        if let StopCondition::Attempts { count } = stop {
            let value = resolve_num(count, "stop attempts count")?;
            if !value.is_finite() || value.fract() != 0.0 || value < 0.0 || value > u64::MAX as f64
            {
                return Err(validation(
                    &scenario.id,
                    format!("stop attempts count {value} is not a non-negative integer"),
                ));
            }
            let count = value as u64;
            duration = Some(match duration {
                Some(d) => d.min(count),
                None => count,
            });
        }
    }
    if duration.is_none() && scenario.stop_conditions.is_empty() {
        return Err(validation(
            &scenario.id,
            "scenario has neither a duration nor stop conditions".to_string(),
        ));
    }

    let mut state: HashMap<String, Value> = match options.initial_state {
        Some(initial) => initial,
        None => {
            let mut fresh: HashMap<String, Value> = HashMap::new();
            for def in defs {
                if def.role == VarRole::State {
                    let initial = def.default.clone().ok_or_else(|| {
                        validation(
                            &scenario.id,
                            format!("state variable {} has no default", def.id),
                        )
                    })?;
                    fresh.insert(def.id.clone(), initial);
                }
            }
            for def in defs {
                if def.role == VarRole::State
                    && def.reset_run_start
                    && let Some(default) = &def.default
                {
                    fresh.insert(def.id.clone(), default.clone());
                }
            }
            fresh
        }
    };

    let empty_roll: HashMap<String, Value> = HashMap::new();
    let mut inventory: std::collections::BTreeMap<String, f64> =
        options.initial_inventory.unwrap_or_default();
    let mut grants_total: HashMap<String, f64> = HashMap::new();
    let mut samples: Vec<f64> = Vec::new();
    let mut attempts_done: u64 = 0;
    let mut trace: Vec<TraceEntry> = Vec::new();
    let mut samples_multi: std::collections::BTreeMap<String, Vec<f64>> =
        std::collections::BTreeMap::new();
    let stopped_by: Option<String>;
    let root_seed = rng.seed();
    let mut stream_counters: HashMap<String, u64> = HashMap::new();

    let time_step_value = match &scenario.time_step {
        Some(field) => {
            let value = resolve_num(field, "time_step")?;
            if !value.is_finite() || value < 0.0 {
                return Err(validation(
                    &scenario.id,
                    format!("time_step value {value} must be finite and >= 0"),
                ));
            }
            value
        }
        None => 1.0,
    };
    let scheduler = &scheduler_rc;
    let mut event_defs: HashMap<String, (Option<f64>, Option<u64>)> = HashMap::new();
    let mut seen_event_ids: Vec<&str> = Vec::new();
    for event in &scenario.events {
        if let Some(domain) = &event.domain
            && scenario.clock_domain.as_deref() != Some(domain.as_str())
        {
            continue;
        }
        if seen_event_ids.contains(&event.id.as_str()) {
            return Err(validation(
                &scenario.id,
                format!("duplicate event id {}", event.id),
            ));
        }
        seen_event_ids.push(&event.id);
        let at = resolve_num(&event.at, "event at")?;
        let every = match &event.every {
            Some(field) => {
                let value = resolve_num(field, "event every")?;
                if !value.is_finite() || value <= 0.0 {
                    return Err(validation(
                        &scenario.id,
                        format!(
                            "event {} every value {value} must be finite and > 0",
                            event.id
                        ),
                    ));
                }
                Some(value)
            }
            None => None,
        };
        scheduler
            .borrow_mut()
            .schedule(at, &event.id, &event.source_id)
            .map_err(|e| validation(&scenario.id, e.to_string()))?;
        event_defs.insert(event.id.clone(), (every, event.max_fires));
    }
    let mut event_fires: HashMap<String, u64> = HashMap::new();
    let mut current_time = 0.0f64;
    let check_invariants = |state: &HashMap<String, Value>, attempts_done: u64| -> Result<()> {
        for invariant in &scenario.invariants {
            let holds = ctx
                .eval_dynamic(&invariant.condition, state, &empty_roll)
                .map_err(|e| {
                    validation(
                        &scenario.id,
                        format!("invariant {} failed to evaluate: {e}", invariant.id),
                    )
                })?;
            match holds.as_bool() {
                Some(true) => {}
                Some(false) => {
                    return Err(validation(
                        &scenario.id,
                        format!(
                            "invariant {} violated at attempt {attempts_done}",
                            invariant.id
                        ),
                    ));
                }
                None => {
                    return Err(validation(
                        &scenario.id,
                        format!("invariant {} is not boolean", invariant.id),
                    ));
                }
            }
        }
        Ok(())
    };

    loop {
        if let Some(flag) = cancel
            && flag.load(std::sync::atomic::Ordering::Relaxed)
        {
            if options.cancel_partial {
                stopped_by = Some("cancelled".to_string());
                break;
            }
            return Err(crate::error::CoreError::Cancelled);
        }
        if let Some(d) = duration
            && attempts_done >= d
        {
            stopped_by = Some("attempts".to_string());
            break;
        }
        if attempts_done >= 10_000_000 {
            return Err(validation(
                &scenario.id,
                "run exceeded 10,000,000 attempts without meeting a stop condition".to_string(),
            ));
        }

        let mut fires_this_tick: u64 = 0;
        loop {
            let next_event = scheduler.borrow_mut().pop_due(current_time);
            let Some(event) = next_event else { break };
            fires_this_tick += 1;
            if fires_this_tick > 1000 {
                return Err(validation(
                    &scenario.id,
                    format!(
                        "event loop limit exceeded at time {current_time} (max 1000 fires per tick)"
                    ),
                ));
            }
            let outcome = attempt_source(
                sources,
                &event.source_id,
                &ctx,
                &mut state,
                rng,
                &mut inventory,
                &mut stream_counters,
                root_seed,
            )
            .map_err(|e| validation(&scenario.id, e.to_string()))?;
            for (item, qty) in &outcome.grants {
                *grants_total.entry(item.clone()).or_insert(0.0) += qty;
            }
            if scenario.track_events && trace.len() < 100_000 {
                trace.push(TraceEntry {
                    attempt: attempts_done,
                    source_id: event.source_id.clone(),
                    success: outcome.success,
                    skipped: outcome.skipped,
                    grants: outcome.grants.clone(),
                });
            }
            check_invariants(&state, attempts_done)?;
            let fires = event_fires.entry(event.id.clone()).or_insert(0);
            *fires += 1;
            if let Some((every, max_fires)) = event_defs.get(&event.id).cloned()
                && let Some(step) = every
                && max_fires.is_none_or(|max| *fires < max)
            {
                scheduler
                    .borrow_mut()
                    .schedule(event.time + step, &event.id, &event.source_id)
                    .map_err(|e| validation(&scenario.id, e.to_string()))?;
            }
        }

        for def in defs {
            if def.role == VarRole::State
                && let Some(when) = &def.reset_when
            {
                let flag = ctx
                    .eval_dynamic(when, &state, &empty_roll)
                    .map_err(|e| validation(&scenario.id, e.to_string()))?;
                match flag.as_bool() {
                    Some(true) => {
                        if let Some(default) = &def.default {
                            state.insert(def.id.clone(), default.clone());
                        }
                    }
                    Some(false) => {}
                    None => {
                        return Err(validation(
                            &scenario.id,
                            format!("reset_when for {} is not boolean", def.id),
                        ));
                    }
                }
            }
        }

        let outcome = attempt_source(
            sources,
            &scenario.source_id,
            &ctx,
            &mut state,
            rng,
            &mut inventory,
            &mut stream_counters,
            root_seed,
        )
        .map_err(|e| validation(&scenario.id, e.to_string()))?;
        attempts_done += 1;
        current_time += time_step_value;
        for (item, qty) in &outcome.grants {
            *grants_total.entry(item.clone()).or_insert(0.0) += qty;
        }
        if scenario.track_events && trace.len() < 100_000 {
            trace.push(TraceEntry {
                attempt: attempts_done,
                source_id: scenario.source_id.clone(),
                success: outcome.success,
                skipped: outcome.skipped,
                grants: outcome.grants.clone(),
            });
        }

        {
            let mut run = AttemptRun {
                sources,
                ctx: &ctx,
                rng,
                depth: 0,
                inventory: &mut inventory,
                stream_counters: &mut stream_counters,
                root_seed,
                entities: ctx.entities_rc(),
                scheduler: ctx.scheduler_rc(),
            };
            let mut update_grants: Vec<(String, f64)> = Vec::new();
            for def in defs {
                if def.role != VarRole::State {
                    continue;
                }
                for update in &def.updates {
                    let fires = match update.on {
                        UpdateTrigger::Attempt => true,
                        UpdateTrigger::Success => !outcome.skipped && outcome.success,
                        UpdateTrigger::Failure => !outcome.skipped && !outcome.success,
                    };
                    if fires {
                        apply_effect(
                            &update.effect,
                            &scenario.id,
                            &mut run,
                            &mut state,
                            &empty_roll,
                            &mut update_grants,
                        )
                        .map_err(|e| validation(&scenario.id, e.to_string()))?;
                    }
                }
            }
            for (item, qty) in &update_grants {
                *grants_total.entry(item.clone()).or_insert(0.0) += qty;
            }
        }

        if let Some(tracked) = &scenario.track_variable {
            let value = ctx
                .eval_dynamic(tracked, &state, &empty_roll)
                .map_err(|e| validation(&scenario.id, e.to_string()))?;
            let sample = value.as_num().ok_or_else(|| {
                validation(
                    &scenario.id,
                    format!("tracked variable {tracked} has no numeric value"),
                )
            })?;
            samples.push(sample);
        }

        for extra in &scenario.track_variables {
            let value = ctx
                .eval_dynamic(extra, &state, &empty_roll)
                .map_err(|e| validation(&scenario.id, e.to_string()))?;
            let sample = value.as_num().ok_or_else(|| {
                validation(
                    &scenario.id,
                    format!("tracked variable {extra} has no numeric value"),
                )
            })?;
            samples_multi.entry(extra.clone()).or_default().push(sample);
        }

        check_invariants(&state, attempts_done)?;

        let mut stop: Option<String> = None;
        for condition in &scenario.stop_conditions {
            let resolve_stop = |field: &FormulaOrValue| -> Result<f64> {
                match field {
                    FormulaOrValue::Literal(v) => Ok(*v),
                    FormulaOrValue::Formula(text) => {
                        let evaluated = ctx
                            .eval_dynamic(text, &state, &empty_roll)
                            .map_err(|e| validation(&scenario.id, e.to_string()))?;
                        evaluated.as_num().ok_or_else(|| {
                            validation(
                                &scenario.id,
                                "stop threshold did not evaluate to a number".to_string(),
                            )
                        })
                    }
                }
            };
            let hit = match condition {
                StopCondition::Attempts { count } => attempts_done >= resolve_stop(count)? as u64,
                StopCondition::LevelReached { variable, value } => {
                    let current = ctx
                        .eval_dynamic(variable, &state, &empty_roll)
                        .map_err(|e| validation(&scenario.id, e.to_string()))?;
                    let threshold = resolve_stop(value)?;
                    current.as_num().is_some_and(|c| c >= threshold)
                }
                StopCondition::ItemObtained { item, quantity } => {
                    grants_total.get(item).copied().unwrap_or(0.0) >= resolve_stop(quantity)?
                }
            };
            if hit {
                stop = Some(match condition {
                    StopCondition::Attempts { .. } => "attempts".to_string(),
                    StopCondition::LevelReached { variable, .. } => {
                        format!("level_reached:{variable}")
                    }
                    StopCondition::ItemObtained { item, .. } => {
                        format!("item_obtained:{item}")
                    }
                });
                break;
            }
        }
        if let Some(reason) = stop {
            stopped_by = Some(reason);
            break;
        }
        if let Some(d) = duration
            && attempts_done >= d
        {
            stopped_by = Some("attempts".to_string());
            break;
        }
    }

    let mut streams_used: Vec<String> = stream_counters.keys().cloned().collect();
    streams_used.sort();
    Ok(RunResult {
        attempts_done,
        grants_total: grants_total.into_iter().collect(),
        inventory,
        trace,
        final_state: state.into_iter().collect(),
        stopped_by,
        samples,
        samples_multi,
        streams_used,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepeatedRuns {
    pub base_seed: u64,
    pub runs: u64,
}

pub fn run_repeated(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    params: RepeatedRuns,
) -> Result<Vec<RunResult>> {
    run_repeated_inner(
        sources, scenario, defs, profiles, curves, params, None, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_repeated_with_entities(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    params: RepeatedRuns,
    entities: crate::variables::SharedEntities,
) -> Result<Vec<RunResult>> {
    run_repeated_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        params,
        None,
        Some(entities),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_repeated_cancellable_with_entities(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    params: RepeatedRuns,
    cancel: &std::sync::atomic::AtomicBool,
    entities: crate::variables::SharedEntities,
) -> Result<Vec<RunResult>> {
    run_repeated_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        params,
        Some(cancel),
        Some(entities),
    )
}

pub fn run_repeated_cancellable(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    params: RepeatedRuns,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Vec<RunResult>> {
    run_repeated_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        params,
        Some(cancel),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_repeated_inner(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    params: RepeatedRuns,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    entities: Option<crate::variables::SharedEntities>,
) -> Result<Vec<RunResult>> {
    let RepeatedRuns { base_seed, runs } = params;
    if runs == 0 {
        return Err(validation(
            &scenario.id,
            "repeated runs must be at least 1".to_string(),
        ));
    }
    let mut results = Vec::with_capacity(runs as usize);
    for index in 0..runs {
        let mut rng = SeededRng::new(base_seed.wrapping_add(index));
        let result = run_scenario_inner(
            sources,
            scenario,
            defs,
            profiles,
            curves.clone(),
            &mut rng,
            RunInnerOptions {
                cancel,
                initial_state: None,
                initial_inventory: None,
                cancel_partial: false,
                entities: entities.clone(),
            },
        )?;
        results.push(result);
    }
    Ok(results)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityStep {
    pub source_id: String,
    pub attempts: u64,
}

pub fn run_activity_sequence(
    sources: &[SourceDef],
    template: &ScenarioDef,
    steps: &[ActivityStep],
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    rng: &mut SeededRng,
) -> Result<Vec<RunResult>> {
    run_activity_sequence_inner(sources, template, steps, defs, profiles, curves, None, rng)
}

#[allow(clippy::too_many_arguments)]
fn run_activity_sequence_inner(
    sources: &[SourceDef],
    template: &ScenarioDef,
    steps: &[ActivityStep],
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    entities: Option<crate::variables::SharedEntities>,
    rng: &mut SeededRng,
) -> Result<Vec<RunResult>> {
    if steps.is_empty() {
        return Err(validation(
            &template.id,
            "activity sequence must contain at least one step".to_string(),
        ));
    }
    let mut results = Vec::with_capacity(steps.len());
    let mut carried_state: Option<HashMap<String, Value>> = None;
    let mut carried_inventory: Option<std::collections::BTreeMap<String, f64>> = None;
    for step in steps {
        let mut step_scenario = template.clone();
        step_scenario.steps = Vec::new();
        step_scenario.events = Vec::new();
        step_scenario.source_id = step.source_id.clone();
        step_scenario.attempts = Some(FormulaOrValue::literal(step.attempts as f64));
        step_scenario.stop_conditions = Vec::new();
        let result = run_scenario_inner(
            sources,
            &step_scenario,
            defs,
            profiles,
            curves.clone(),
            rng,
            RunInnerOptions {
                cancel: None,
                initial_state: carried_state.take(),
                initial_inventory: carried_inventory.take(),
                cancel_partial: false,
                entities: entities.clone(),
            },
        )?;
        carried_state = Some(
            result
                .final_state
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        carried_inventory = Some(result.inventory.clone());
        results.push(result);
    }
    Ok(results)
}

#[derive(Debug, Clone, PartialEq)]
pub struct SweepRow {
    pub value: Value,
    pub attempts_done: u64,
    pub mean_sample: Option<f64>,
    pub p50_sample: Option<f64>,
    pub p90_sample: Option<f64>,
    pub final_state: std::collections::BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SweepSpec {
    pub variable: String,
    pub values: Vec<Value>,
    pub base_seed: u64,
}

pub fn run_sweep(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    spec: &SweepSpec,
) -> Result<Vec<SweepRow>> {
    run_sweep_inner(sources, scenario, defs, profiles, curves, spec, None)
}

#[allow(clippy::too_many_arguments)]
pub fn run_sweep_with_entities(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    spec: &SweepSpec,
    entities: crate::variables::SharedEntities,
) -> Result<Vec<SweepRow>> {
    run_sweep_inner(
        sources,
        scenario,
        defs,
        profiles,
        curves,
        spec,
        Some(entities),
    )
}

fn run_sweep_inner(
    sources: &[SourceDef],
    scenario: &ScenarioDef,
    defs: &[VariableDef],
    profiles: &[ProfileDef],
    curves: HashMap<String, crate::formula::Curve>,
    spec: &SweepSpec,
    entities: Option<crate::variables::SharedEntities>,
) -> Result<Vec<SweepRow>> {
    match defs.iter().find(|d| d.id == spec.variable) {
        Some(def) if def.role == VarRole::Input => {}
        Some(def) => {
            return Err(validation(
                &scenario.id,
                format!(
                    "sweep variable {} has role {:?}; only input variables can be swept",
                    spec.variable, def.role
                ),
            ));
        }
        None => {
            return Err(validation(
                &scenario.id,
                format!("sweep variable {} is not defined", spec.variable),
            ));
        }
    }
    let mut rows = Vec::with_capacity(spec.values.len());
    for (index, value) in spec.values.iter().enumerate() {
        let mut row_scenario = scenario.clone();
        row_scenario
            .inputs
            .insert(spec.variable.clone(), value.clone());
        let mut rng = SeededRng::new(spec.base_seed.wrapping_add(index as u64));
        let result = run_scenario_inner(
            sources,
            &row_scenario,
            defs,
            profiles,
            curves.clone(),
            &mut rng,
            RunInnerOptions {
                cancel: None,
                initial_state: None,
                initial_inventory: None,
                cancel_partial: false,
                entities: entities.clone(),
            },
        )?;
        rows.push(SweepRow {
            value: value.clone(),
            attempts_done: result.attempts_done,
            mean_sample: crate::analysis::mean(&result.samples),
            p50_sample: crate::analysis::percentile(&result.samples, 50.0),
            p90_sample: crate::analysis::percentile(&result.samples, 90.0),
            final_state: result.final_state,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::{Effect, SourceKind};
    use crate::variables::{FormulaOrValue, StateUpdate, VarKind};

    fn chance_source(p: f64) -> SourceDef {
        SourceDef {
            id: "roll".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            condition: None,
            probability: Some(FormulaOrValue::literal(p)),
            min: None,
            max: None,
            dice_count: None,
            dice_sides: None,
            dice_modifier: None,
            keep_mode: crate::dice::KeepMode::None,
            keep: None,
            keep_count: None,
            draws_range: None,
            target: None,
            draws: None,
            replacement: None,
            mean: None,
            stddev: None,
            rate: None,
            stream: None,
            outcomes: vec![],
        }
    }

    #[test]
    fn pity_updates_guarantee_drop_by_attempt_20() {
        let mut source = chance_source(0.0);
        source.probability = Some(FormulaOrValue::formula("pity_chance"));
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "grant-gem".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::GrantItem {
                item: "gem".to_string(),
                quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(1.0)),
            }],
        }];
        let mut counter =
            VariableDef::state("counter_since_drop", VarKind::Number, Value::Num(0.0));
        counter.updates = vec![
            StateUpdate {
                on: UpdateTrigger::Failure,
                effect: Effect::Add {
                    variable: "counter_since_drop".to_string(),
                    value: FormulaOrValue::literal(1.0),
                },
            },
            StateUpdate {
                on: UpdateTrigger::Success,
                effect: Effect::Set {
                    variable: "counter_since_drop".to_string(),
                    value: FormulaOrValue::literal(0.0),
                },
            },
        ];
        let defs = vec![
            counter,
            VariableDef::derived(
                "pity_chance",
                VarKind::Number,
                "min(0.05 + 0.05 * counter_since_drop, 1)",
            ),
        ];
        let scenario = ScenarioDef {
            id: "pity-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: None,
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![StopCondition::ItemObtained {
                item: "gem".to_string(),
                quantity: FormulaOrValue::literal(1.0),
            }],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        for seed in [1u64, 2, 3, 99] {
            let mut rng = SeededRng::new(seed);
            let result = run_scenario(
                &[source.clone()],
                &scenario,
                &defs,
                &[],
                HashMap::new(),
                &mut rng,
            )
            .unwrap();
            assert!(
                result.attempts_done <= 20,
                "seed {seed}: {}",
                result.attempts_done
            );
            assert_eq!(result.grants_total["gem"], 1.0);
            assert_eq!(result.stopped_by.as_deref(), Some("item_obtained:gem"));
        }
    }

    #[test]
    fn level_reached_stop_halts_at_exact_attempt() {
        let mut source = chance_source(1.0);
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "gain".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "xp".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let defs = vec![VariableDef::state("xp", VarKind::Number, Value::Num(0.0))];
        let scenario = ScenarioDef {
            id: "level-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(1000.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![StopCondition::LevelReached {
                variable: "xp".to_string(),
                value: FormulaOrValue::literal(100.0),
            }],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result =
            run_scenario(&[source], &scenario, &defs, &[], HashMap::new(), &mut rng).unwrap();
        assert_eq!(result.attempts_done, 10);
        assert_eq!(result.final_state["xp"].as_num().unwrap(), 100.0);
        assert_eq!(result.stopped_by.as_deref(), Some("level_reached:xp"));
    }

    #[test]
    fn reset_when_applies_at_attempt_start() {
        let mut counter = VariableDef::state("counter", VarKind::Number, Value::Num(0.0));
        counter.updates = vec![StateUpdate {
            on: UpdateTrigger::Attempt,
            effect: Effect::Add {
                variable: "counter".to_string(),
                value: FormulaOrValue::literal(1.0),
            },
        }];
        counter.reset_when = Some("counter >= 3".to_string());
        let defs = vec![counter];
        let scenario = ScenarioDef {
            id: "reset-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(4.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.5)],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 4);
        assert_eq!(result.final_state["counter"].as_num().unwrap(), 1.0);
    }

    #[test]
    fn scenario_without_duration_or_stops_rejected() {
        let scenario = ScenarioDef {
            id: "empty".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: None,
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        assert!(
            run_scenario(
                &[chance_source(0.5)],
                &scenario,
                &[],
                &[],
                HashMap::new(),
                &mut rng,
            )
            .is_err()
        );
    }

    #[test]
    fn tracked_variable_samples_feed_percentiles() {
        let mut source = chance_source(1.0);
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "gain".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "xp".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let defs = vec![VariableDef::state("xp", VarKind::Number, Value::Num(0.0))];
        let scenario = ScenarioDef {
            id: "track-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: Some("xp".to_string()),
            attempts: Some(FormulaOrValue::literal(100.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result =
            run_scenario(&[source], &scenario, &defs, &[], HashMap::new(), &mut rng).unwrap();
        assert_eq!(result.samples.len(), 100);
        assert_eq!(
            crate::analysis::percentile(&result.samples, 50.0),
            Some(505.0)
        );
        assert_eq!(
            crate::analysis::percentile(&result.samples, 100.0),
            Some(1000.0)
        );
        assert_eq!(crate::analysis::mean(&result.samples), Some(505.0));
    }

    #[test]
    fn sweep_varies_input_per_row() {
        let mut source = chance_source(0.0);
        source.probability = Some(FormulaOrValue::formula("p"));
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "gain".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "xp".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let defs = vec![
            VariableDef::input("p", VarKind::Number, Value::Num(0.5)),
            VariableDef::state("xp", VarKind::Number, Value::Num(0.0)),
        ];
        let scenario = ScenarioDef {
            id: "sweep-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: Some("xp".to_string()),
            attempts: Some(FormulaOrValue::literal(100.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let values = vec![Value::Num(0.0), Value::Num(1.0)];
        let rows = run_sweep(
            &[source],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &SweepSpec {
                variable: "p".to_string(),
                values,
                base_seed: 42,
            },
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].value, Value::Num(0.0));
        assert_eq!(rows[0].mean_sample, Some(0.0));
        assert_eq!(rows[1].mean_sample, Some(505.0));
        assert!((rows[1].p90_sample.unwrap() - 901.0).abs() < 1e-9);
    }

    #[test]
    fn sweep_rejects_non_input_variables() {
        let defs = vec![
            VariableDef::input("p", VarKind::Number, Value::Num(0.5)),
            VariableDef::state("xp", VarKind::Number, Value::Num(0.0)),
            VariableDef::derived("double_p", VarKind::Number, "p * 2"),
        ];
        let scenario = ScenarioDef {
            id: "sweep-guard".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(1.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        for variable in ["xp", "double_p", "missing"] {
            let spec = SweepSpec {
                variable: variable.to_string(),
                values: vec![Value::Num(1.0)],
                base_seed: 0,
            };
            assert!(
                run_sweep(
                    &[chance_source(0.5)],
                    &scenario,
                    &defs,
                    &[],
                    HashMap::new(),
                    &spec,
                )
                .is_err(),
                "variable {variable}"
            );
        }
    }

    #[test]
    fn repeated_runs_are_deterministic_per_seed() {
        let defs = vec![VariableDef::state("xp", VarKind::Number, Value::Num(0.0))];
        let scenario = ScenarioDef {
            id: "repeat-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(50.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let first = run_repeated(
            &[chance_source(0.5)],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            RepeatedRuns {
                base_seed: 10,
                runs: 3,
            },
        )
        .unwrap();
        let second = run_repeated(
            &[chance_source(0.5)],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            RepeatedRuns {
                base_seed: 10,
                runs: 3,
            },
        )
        .unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 3);
        assert!(
            run_repeated(
                &[chance_source(0.5)],
                &scenario,
                &defs,
                &[],
                HashMap::new(),
                RepeatedRuns {
                    base_seed: 10,
                    runs: 0,
                },
            )
            .is_err()
        );
    }

    #[test]
    fn duration_is_minimum_of_attempts_and_hours() {
        let scenario = ScenarioDef {
            id: "min-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(100.0)),
            hours: Some(FormulaOrValue::literal(1.0)),
            attempts_per_hour: Some(FormulaOrValue::literal(10.0)),
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.0)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 10);
    }

    #[test]
    fn skipped_attempts_still_apply_attempt_updates() {
        let mut source = chance_source(1.0);
        source.condition = Some("false".to_string());
        let mut counter = VariableDef::state("counter", VarKind::Number, Value::Num(0.0));
        counter.updates = vec![StateUpdate {
            on: UpdateTrigger::Attempt,
            effect: Effect::Add {
                variable: "counter".to_string(),
                value: FormulaOrValue::literal(1.0),
            },
        }];
        let scenario = ScenarioDef {
            id: "skip-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(3.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[source],
            &scenario,
            &[counter],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 3);
        assert_eq!(result.final_state["counter"].as_num().unwrap(), 3.0);
    }

    #[test]
    fn level_reached_resolves_derived_variables() {
        let mut xp = VariableDef::state("xp", VarKind::Number, Value::Num(0.0));
        xp.updates = vec![StateUpdate {
            on: UpdateTrigger::Attempt,
            effect: Effect::Add {
                variable: "xp".to_string(),
                value: FormulaOrValue::literal(10.0),
            },
        }];
        let defs = vec![
            xp,
            VariableDef::derived("xp_double", VarKind::Number, "xp * 2"),
        ];
        let scenario = ScenarioDef {
            id: "derived-level".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: Some("xp_double".to_string()),
            attempts: Some(FormulaOrValue::literal(100.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![StopCondition::LevelReached {
                variable: "xp_double".to_string(),
                value: FormulaOrValue::literal(100.0),
            }],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.0)],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 5);
        assert_eq!(result.samples, vec![20.0, 40.0, 60.0, 80.0, 100.0]);
    }

    #[test]
    fn cancellable_run_stops_when_flag_set() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let scenario = ScenarioDef {
            id: "cancel-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(100.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let preset = AtomicBool::new(true);
        let mut rng = SeededRng::new(1);
        let result = run_scenario_cancellable(
            &[chance_source(0.5)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
            &preset,
        );
        assert!(matches!(result, Err(crate::error::CoreError::Cancelled)));

        let flag = Arc::new(AtomicBool::new(false));
        let flag_clone = flag.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            flag_clone.store(true, Ordering::Relaxed);
        });
        let long_scenario = ScenarioDef {
            attempts: Some(FormulaOrValue::literal(10_000_000.0)),
            ..scenario.clone()
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario_cancellable(
            &[chance_source(0.5)],
            &long_scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
            &flag,
        );
        handle.join().unwrap();
        assert!(matches!(result, Err(crate::error::CoreError::Cancelled)));

        let preset = AtomicBool::new(true);
        let mut rng = SeededRng::new(1);
        let partial = run_scenario_cancellable_partial(
            &[chance_source(0.5)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
            &preset,
        )
        .unwrap();
        assert_eq!(partial.attempts_done, 0);
        assert_eq!(partial.stopped_by.as_deref(), Some("cancelled"));
    }

    #[test]
    fn level_up_via_derived_threshold_and_set_effect() {
        let mut source = chance_source(1.0);
        source.outcomes = vec![
            crate::sources::OutcomeDef {
                id: "level-up".to_string(),
                enabled: true,
                condition: Some("xp >= xp_needed".to_string()),
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects: vec![
                    Effect::Subtract {
                        variable: "xp".to_string(),
                        value: FormulaOrValue::formula("xp_needed"),
                    },
                    Effect::Set {
                        variable: "level".to_string(),
                        value: FormulaOrValue::formula("level + 1"),
                    },
                ],
            },
            crate::sources::OutcomeDef {
                id: "gain".to_string(),
                enabled: true,
                condition: None,
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects: vec![Effect::Add {
                    variable: "xp".to_string(),
                    value: FormulaOrValue::literal(30.0),
                }],
            },
        ];
        let defs = vec![
            VariableDef::state("level", VarKind::Number, Value::Num(1.0)),
            VariableDef::state("xp", VarKind::Number, Value::Num(0.0)),
            VariableDef::derived("xp_needed", VarKind::Number, "level * 100"),
        ];
        let scenario = ScenarioDef {
            id: "level-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(10.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result =
            run_scenario(&[source], &scenario, &defs, &[], HashMap::new(), &mut rng).unwrap();
        assert_eq!(result.attempts_done, 10);
        assert_eq!(result.final_state["level"].as_num().unwrap(), 2.0);
        assert_eq!(result.final_state["xp"].as_num().unwrap(), 200.0);
    }

    #[test]
    fn attempts_accepts_formula() {
        let defs = vec![VariableDef::input(
            "level",
            VarKind::Number,
            Value::Num(3.0),
        )];
        let scenario = ScenarioDef {
            id: "formula-attempts".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::formula("level * 10")),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.0)],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 30);
    }

    #[test]
    fn activity_sequence_carries_state_between_steps() {
        let mut grind = chance_source(1.0);
        grind.id = "grind".to_string();
        grind.outcomes = vec![crate::sources::OutcomeDef {
            id: "gain".to_string(),
            enabled: true,
            condition: None,
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "xp".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let mut spend = chance_source(1.0);
        spend.id = "spend".to_string();
        spend.condition = Some("xp >= 50".to_string());
        spend.outcomes = vec![crate::sources::OutcomeDef {
            id: "buy".to_string(),
            enabled: true,
            condition: None,
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![
                Effect::Subtract {
                    variable: "xp".to_string(),
                    value: FormulaOrValue::literal(50.0),
                },
                Effect::GrantItem {
                    item: "gem".to_string(),
                    quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(1.0)),
                },
            ],
        }];
        let defs = vec![VariableDef::state("xp", VarKind::Number, Value::Num(0.0))];
        let template = ScenarioDef {
            id: "sequence".to_string(),
            name: String::new(),
            source_id: "grind".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(1.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let steps = vec![
            ActivityStep {
                source_id: "grind".to_string(),
                attempts: 10,
            },
            ActivityStep {
                source_id: "spend".to_string(),
                attempts: 2,
            },
        ];
        let mut rng = SeededRng::new(1);
        let results = run_activity_sequence(
            &[grind.clone(), spend.clone()],
            &template,
            &steps,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].final_state["xp"].as_num().unwrap(), 100.0);
        assert_eq!(results[1].grants_total["gem"], 2.0);
        assert_eq!(results[1].final_state["xp"].as_num().unwrap(), 0.0);
        let mut stepped = template.clone();
        stepped.steps = steps.clone();
        let mut rng = SeededRng::new(1);
        let aggregated = run_scenario(
            &[grind, spend],
            &stepped,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(aggregated.attempts_done, 12);
        assert_eq!(aggregated.grants_total["gem"], 2.0);
        assert_eq!(aggregated.final_state["xp"].as_num().unwrap(), 0.0);
        assert!(
            run_activity_sequence(
                &[chance_source(1.0)],
                &template,
                &[],
                &defs,
                &[],
                HashMap::new(),
                &mut rng,
            )
            .is_err()
        );
    }

    #[test]
    fn inventory_grant_sell_and_insufficient_errors() {
        let mut hunt = chance_source(1.0);
        hunt.id = "hunt".to_string();
        hunt.outcomes = vec![
            crate::sources::OutcomeDef {
                id: "find".to_string(),
                enabled: true,
                condition: Some("success".to_string()),
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects: vec![Effect::GrantItem {
                    item: "gem".to_string(),
                    quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(2.0)),
                }],
            },
            crate::sources::OutcomeDef {
                id: "sell-one".to_string(),
                enabled: true,
                condition: Some("success".to_string()),
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects: vec![Effect::SellItem {
                    item: "gem".to_string(),
                    quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(1.0)),
                    variable: "gold".to_string(),
                    value: FormulaOrValue::literal(15.0),
                }],
            },
        ];
        let defs = vec![VariableDef::state("gold", VarKind::Number, Value::Num(0.0))];
        let scenario = ScenarioDef {
            id: "farm".to_string(),
            name: String::new(),
            source_id: "hunt".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(3.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[hunt.clone()],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.grants_total["gem"], 6.0);
        assert_eq!(result.inventory["gem"], 3.0);
        assert_eq!(result.final_state["gold"].as_num().unwrap(), 45.0);

        let mut greedy = chance_source(1.0);
        greedy.id = "greedy".to_string();
        greedy.outcomes = vec![crate::sources::OutcomeDef {
            id: "sell-three".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::SellItem {
                item: "gem".to_string(),
                quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(3.0)),
                variable: "gold".to_string(),
                value: FormulaOrValue::literal(15.0),
            }],
        }];
        let greedy_scenario = ScenarioDef {
            source_id: "greedy".to_string(),
            attempts: Some(FormulaOrValue::literal(2.0)),
            ..scenario.clone()
        };
        let mut rng = SeededRng::new(1);
        assert!(
            run_scenario(
                &[greedy],
                &greedy_scenario,
                &defs,
                &[],
                HashMap::new(),
                &mut rng
            )
            .is_err()
        );
    }

    #[test]
    fn sell_all_liquidates_inventory_into_variable() {
        let defs = vec![VariableDef::state("gold", VarKind::Number, Value::Num(0.0))];
        let mut source = chance_source(1.0);
        source.id = "vendor".to_string();
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "sell-all".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::SellAllItems {
                variable: "gold".to_string(),
                prices: vec![
                    crate::sources::SellPrice {
                        item: "gem".to_string(),
                        value: FormulaOrValue::literal(15.0),
                    },
                    crate::sources::SellPrice {
                        item: "fang".to_string(),
                        value: FormulaOrValue::literal(4.0),
                    },
                ],
            }],
        }];
        let scenario = ScenarioDef {
            id: "vendor-run".to_string(),
            name: String::new(),
            source_id: "vendor".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(1.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut hunt = chance_source(1.0);
        hunt.id = "hunt".to_string();
        hunt.outcomes = vec![crate::sources::OutcomeDef {
            id: "find".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![
                Effect::GrantItem {
                    item: "gem".to_string(),
                    quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(2.0)),
                },
                Effect::GrantItem {
                    item: "fang".to_string(),
                    quantity: crate::sources::GrantQuantity::amount(FormulaOrValue::literal(3.0)),
                },
            ],
        }];
        let stepped = ScenarioDef {
            steps: vec![
                ActivityStep {
                    source_id: "hunt".to_string(),
                    attempts: 1,
                },
                ActivityStep {
                    source_id: "vendor".to_string(),
                    attempts: 1,
                },
            ],
            ..scenario.clone()
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[hunt, source],
            &stepped,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.final_state["gold"].as_num().unwrap(), 42.0);
        assert!(result.inventory.is_empty());
        assert_eq!(result.grants_total["gem"], 2.0);
    }

    #[test]
    fn scheduled_events_fire_on_the_clock() {
        let mut bonus = chance_source(1.0);
        bonus.id = "bonus".to_string();
        bonus.outcomes = vec![crate::sources::OutcomeDef {
            id: "pay".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "bonus_total".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let defs = vec![VariableDef::state(
            "bonus_total",
            VarKind::Number,
            Value::Num(0.0),
        )];
        let scenario = ScenarioDef {
            id: "clocked".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(5.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            time_step: Some(FormulaOrValue::literal(2.0)),
            events: vec![ScheduledEventDef {
                id: "bonus-tick".to_string(),
                at: FormulaOrValue::literal(3.0),
                source_id: "bonus".to_string(),
                every: Some(FormulaOrValue::literal(4.0)),
                max_fires: None,
                domain: None,
            }],
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.0), bonus],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 5);
        assert_eq!(result.final_state["bonus_total"].as_num().unwrap(), 20.0);
    }

    #[test]
    fn trace_records_attempts_when_enabled() {
        let scenario = ScenarioDef {
            id: "traced".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(3.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: true,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.5)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.trace.len(), 3);
        assert_eq!(result.trace[0].attempt, 1);
        assert_eq!(result.trace[2].attempt, 3);
        assert_eq!(result.trace[0].source_id, "roll");

        let untraced = ScenarioDef {
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            ..scenario.clone()
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.5)],
            &untraced,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert!(result.trace.is_empty());
    }

    #[test]
    fn entity_mutation_create_delete_flow_through_aggregates() {
        let mut total = VariableDef::derived("total_spending", VarKind::Number, "0");
        total.formula = None;
        total.aggregate = Some(crate::variables::AggregateSpec {
            entity: "customer".to_string(),
            property: "spending".to_string(),
            op: crate::variables::AggregateOp::Sum,
            filter_property: None,
            filter_value: None,
        });
        let mut count = VariableDef::derived("customer_count", VarKind::Number, "0");
        count.formula = None;
        count.aggregate = Some(crate::variables::AggregateSpec {
            entity: "customer".to_string(),
            property: String::new(),
            op: crate::variables::AggregateOp::Count,
            filter_property: None,
            filter_value: None,
        });
        let defs = vec![total, count];
        let runtime = crate::variables::EntityRuntime::new(
            [(
                "customer".to_string(),
                vec![
                    (
                        "spending".to_string(),
                        VarKind::Number,
                        Value::Num(0.0),
                        None,
                    ),
                    ("active".to_string(), VarKind::Bool, Value::Bool(true), None),
                ],
            )]
            .into_iter()
            .collect(),
            [(
                "customer".to_string(),
                vec![
                    (
                        "c1".to_string(),
                        HashMap::from([("spending".to_string(), Value::Num(10.0))]),
                    ),
                    (
                        "c2".to_string(),
                        HashMap::from([("spending".to_string(), Value::Num(20.0))]),
                    ),
                ],
            )]
            .into_iter()
            .collect(),
        );
        let entities = crate::variables::shared_entities(runtime);
        let mut source = chance_source(1.0);
        source.id = "act".to_string();
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "mutate".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![
                Effect::AddEntityProperty {
                    entity: "c1".to_string(),
                    property: "spending".to_string(),
                    value: FormulaOrValue::literal(5.0),
                },
                Effect::CreateEntity {
                    entity: "c3".to_string(),
                    def_id: "customer".to_string(),
                    values: HashMap::from([("spending".to_string(), FormulaOrValue::literal(7.0))]),
                },
                Effect::DeleteEntity {
                    entity: "c2".to_string(),
                },
            ],
        }];
        let scenario = ScenarioDef {
            id: "entities-run".to_string(),
            name: String::new(),
            source_id: "act".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: Some("total_spending".to_string()),
            attempts: Some(FormulaOrValue::literal(1.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario_with_entities(
            &[source],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            entities.clone(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.samples, vec![22.0]);
        let runtime = entities.borrow();
        assert!(
            runtime.contains("c2"),
            "caller runtime is untouched: each run clones entity state"
        );
        assert!(!runtime.contains("c3"));
        let c1 = runtime.instances["customer"]
            .iter()
            .find(|(id, _)| id == "c1")
            .unwrap();
        assert_eq!(c1.1["spending"], Value::Num(10.0));
    }

    #[test]
    fn transfer_is_atomic_and_invariants_enforced() {
        let mut source = chance_source(1.0);
        source.id = "move".to_string();
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "shift".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Transfer {
                from: "warehouse".to_string(),
                to: "shop".to_string(),
                amount: FormulaOrValue::literal(4.0),
            }],
        }];
        let defs = vec![
            VariableDef::state("warehouse", VarKind::Number, Value::Num(10.0)),
            VariableDef::state("shop", VarKind::Number, Value::Num(0.0)),
        ];
        let scenario = ScenarioDef {
            id: "transfer-run".to_string(),
            name: String::new(),
            source_id: "move".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(2.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![InvariantDef {
                id: "shop-capped".to_string(),
                condition: "shop <= 5".to_string(),
            }],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[source.clone()],
            &ScenarioDef {
                attempts: Some(FormulaOrValue::literal(1.0)),
                invariants: vec![],
                track_variables: vec![],
                clock_domain: None,
                ..scenario.clone()
            },
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.final_state["warehouse"].as_num().unwrap(), 6.0);
        assert_eq!(result.final_state["shop"].as_num().unwrap(), 4.0);

        let mut rng = SeededRng::new(1);
        let violated = run_scenario(
            &[source.clone()],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap_err()
        .to_string();
        assert!(violated.contains("shop-capped"), "error: {violated}");

        let greedy = ScenarioDef {
            attempts: Some(FormulaOrValue::literal(3.0)),
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            ..scenario.clone()
        };
        let mut rng = SeededRng::new(1);
        assert!(run_scenario(&[source], &greedy, &defs, &[], HashMap::new(), &mut rng).is_err());
    }

    #[test]
    fn same_timestamp_event_loop_is_capped() {
        let scenario = ScenarioDef {
            id: "loopy".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(3.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: Some(FormulaOrValue::literal(2.0)),
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![ScheduledEventDef {
                id: "spin".to_string(),
                at: FormulaOrValue::literal(0.0),
                source_id: "roll".to_string(),
                every: Some(FormulaOrValue::literal(0.001)),
                max_fires: None,
                domain: None,
            }],
        };
        let mut rng = SeededRng::new(1);
        let error = run_scenario(
            &[chance_source(0.0)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("event loop limit"), "error: {error}");
    }

    #[test]
    fn clock_domains_and_event_invariants() {
        let mut bonus = chance_source(1.0);
        bonus.id = "bonus".to_string();
        bonus.outcomes = vec![crate::sources::OutcomeDef {
            id: "pay".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "bonus_total".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let defs = vec![VariableDef::state(
            "bonus_total",
            VarKind::Number,
            Value::Num(0.0),
        )];
        let base = ScenarioDef {
            id: "clocked2".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(2.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: Some(FormulaOrValue::literal(1.0)),
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![ScheduledEventDef {
                id: "ev".to_string(),
                at: FormulaOrValue::literal(0.0),
                source_id: "bonus".to_string(),
                every: None,
                max_fires: None,
                domain: Some("combat".to_string()),
            }],
        };
        let sources = vec![chance_source(0.0), bonus];
        let mut rng = SeededRng::new(1);
        let result = run_scenario(&sources, &base, &defs, &[], HashMap::new(), &mut rng).unwrap();
        assert_eq!(result.final_state["bonus_total"].as_num().unwrap(), 0.0);

        let in_domain = ScenarioDef {
            clock_domain: Some("combat".to_string()),
            invariants: vec![InvariantDef {
                id: "bonus-capped".to_string(),
                condition: "bonus_total <= 5".to_string(),
            }],
            ..base.clone()
        };
        let mut rng = SeededRng::new(1);
        let error = run_scenario(&sources, &in_domain, &defs, &[], HashMap::new(), &mut rng)
            .unwrap_err()
            .to_string();
        assert!(error.contains("bonus-capped"), "error: {error}");
    }

    #[test]
    fn transfer_conserves_and_is_atomic() {
        let mut source = chance_source(1.0);
        source.id = "move".to_string();
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "shift".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Transfer {
                from: "warehouse".to_string(),
                to: "shop".to_string(),
                amount: FormulaOrValue::Formula("amt".to_string()),
            }],
        }];
        let defs = vec![
            VariableDef::state("warehouse", VarKind::Number, Value::Num(10.0)),
            VariableDef::state("shop", VarKind::Number, Value::Num(0.0)),
            VariableDef::state("amt", VarKind::Number, Value::Num(0.0)),
        ];
        let ctx = EvalContext::new(defs.clone(), HashMap::new(), HashMap::new());
        let mut rng = SeededRng::new(99);
        for _ in 0..200 {
            let amount = (rng.next_u64() % 15) as f64;
            let mut state: HashMap<String, Value> = [
                ("warehouse".to_string(), Value::Num(10.0)),
                ("shop".to_string(), Value::Num(0.0)),
                ("amt".to_string(), Value::Num(amount)),
            ]
            .into_iter()
            .collect();
            let mut inventory = std::collections::BTreeMap::new();
            let mut counters: HashMap<String, u64> = HashMap::new();
            let result = crate::sources::attempt_source(
                &[source.clone()],
                "move",
                &ctx,
                &mut state,
                &mut rng,
                &mut inventory,
                &mut counters,
                99,
            );
            let warehouse = state["warehouse"].as_num().unwrap();
            let shop = state["shop"].as_num().unwrap();
            if amount <= 10.0 {
                assert!(result.is_ok());
                assert!(((warehouse + shop) - 10.0).abs() < 1e-9);
                assert_eq!(shop, amount);
            } else {
                assert!(result.is_err());
                assert_eq!(warehouse, 10.0);
                assert_eq!(shop, 0.0);
            }
        }
    }

    #[test]
    fn unused_definitions_do_not_change_results() {
        let scenario = ScenarioDef {
            id: "meta".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(10.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![],
        };
        let mut rng = SeededRng::new(5);
        let plain = run_scenario(
            &[chance_source(0.5)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        let mut extra_source = chance_source(0.9);
        extra_source.id = "unused".to_string();
        let mut rng = SeededRng::new(5);
        let with_extra = run_scenario(
            &[chance_source(0.5), extra_source],
            &scenario,
            &[VariableDef::input(
                "unused_var",
                VarKind::Number,
                Value::Num(3.0),
            )],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(plain.attempts_done, with_extra.attempts_done);
        assert_eq!(plain.grants_total, with_extra.grants_total);
        assert_eq!(plain.final_state, with_extra.final_state);
    }

    #[test]
    fn cancel_event_effect_prevents_scheduled_firing() {
        let mut bonus = chance_source(1.0);
        bonus.id = "bonus".to_string();
        bonus.outcomes = vec![crate::sources::OutcomeDef {
            id: "pay".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "bonus_total".to_string(),
                value: FormulaOrValue::literal(10.0),
            }],
        }];
        let mut main = chance_source(1.0);
        main.id = "main".to_string();
        main.outcomes = vec![crate::sources::OutcomeDef {
            id: "cancel".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::CancelEvent {
                id: "bonus-ev".to_string(),
            }],
        }];
        let defs = vec![VariableDef::state(
            "bonus_total",
            VarKind::Number,
            Value::Num(0.0),
        )];
        let scenario = ScenarioDef {
            id: "cancelling".to_string(),
            name: String::new(),
            source_id: "main".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(3.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: Some(FormulaOrValue::literal(1.0)),
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![ScheduledEventDef {
                id: "bonus-ev".to_string(),
                at: FormulaOrValue::literal(2.0),
                source_id: "bonus".to_string(),
                every: None,
                max_fires: None,
                domain: None,
            }],
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[main, bonus],
            &scenario,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.final_state["bonus_total"].as_num().unwrap(), 0.0);
    }

    #[test]
    fn streamed_source_isolated_from_unrelated_event_rolls() {
        let mut streamed = chance_source(0.5);
        streamed.id = "streamed".to_string();
        streamed.stream = Some("alpha".to_string());
        streamed.outcomes = vec![crate::sources::OutcomeDef {
            id: "hit".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "hits".to_string(),
                value: FormulaOrValue::literal(1.0),
            }],
        }];
        let mut plain = chance_source(0.5);
        plain.id = "plain".to_string();
        plain.outcomes = vec![crate::sources::OutcomeDef {
            id: "noise".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "junk".to_string(),
                value: FormulaOrValue::literal(1.0),
            }],
        }];
        let defs = vec![
            VariableDef::state("hits", VarKind::Number, Value::Num(0.0)),
            VariableDef::state("junk", VarKind::Number, Value::Num(0.0)),
        ];
        let base = ScenarioDef {
            id: "isolated".to_string(),
            name: String::new(),
            source_id: "streamed".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: Some("hits".to_string()),
            attempts: Some(FormulaOrValue::literal(20.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: Some(FormulaOrValue::literal(1.0)),
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![],
        };
        let mut rng = SeededRng::new(7);
        let alone = run_scenario(
            &[streamed.clone(), plain.clone()],
            &base,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        let with_events = ScenarioDef {
            events: vec![ScheduledEventDef {
                id: "noise-ev".to_string(),
                at: FormulaOrValue::literal(0.0),
                source_id: "plain".to_string(),
                every: Some(FormulaOrValue::literal(1.0)),
                max_fires: None,
                domain: None,
            }],
            ..base.clone()
        };
        let mut rng = SeededRng::new(7);
        let interleaved = run_scenario(
            &[streamed, plain],
            &with_events,
            &defs,
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(alone.samples, interleaved.samples);
        assert!(interleaved.final_state["junk"].as_num().unwrap() > 0.0);
    }

    #[test]
    fn streamed_outcomes_survive_unrelated_event_rolls() {
        let mut streamed = chance_source(0.5);
        streamed.id = "streamed".to_string();
        streamed.stream = Some("alpha".to_string());
        streamed.outcomes = vec![crate::sources::OutcomeDef {
            id: "hit".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "hits".to_string(),
                value: FormulaOrValue::literal(1.0),
            }],
        }];
        let mut plain = chance_source(0.5);
        plain.id = "plain".to_string();
        plain.outcomes = vec![crate::sources::OutcomeDef {
            id: "noise".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::Add {
                variable: "junk".to_string(),
                value: FormulaOrValue::literal(1.0),
            }],
        }];
        let defs = vec![
            VariableDef::state("hits", VarKind::Number, Value::Num(0.0)),
            VariableDef::state("junk", VarKind::Number, Value::Num(0.0)),
        ];
        let base = ScenarioDef {
            id: "iso".to_string(),
            name: String::new(),
            source_id: "streamed".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: Some("hits".to_string()),
            attempts: Some(FormulaOrValue::literal(20.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: Some(FormulaOrValue::literal(1.0)),
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![],
        };
        let sources = vec![streamed.clone(), plain.clone()];
        let mut rng = SeededRng::new(7);
        let alone = run_scenario(&sources, &base, &defs, &[], HashMap::new(), &mut rng).unwrap();
        let with_events = ScenarioDef {
            events: vec![ScheduledEventDef {
                id: "noise-ev".to_string(),
                at: FormulaOrValue::literal(0.0),
                source_id: "plain".to_string(),
                every: Some(FormulaOrValue::literal(1.0)),
                max_fires: None,
                domain: None,
            }],
            ..base.clone()
        };
        let mut rng = SeededRng::new(7);
        let interleaved =
            run_scenario(&sources, &with_events, &defs, &[], HashMap::new(), &mut rng).unwrap();
        assert_eq!(alone.samples, interleaved.samples);
        assert!(interleaved.final_state["junk"].as_num().unwrap() > 0.0);
    }

    #[test]
    fn repeated_runs_get_fresh_entity_state() {
        let entities = crate::variables::shared_entities(crate::variables::EntityRuntime::new(
            [(
                "machine".to_string(),
                vec![("rate".to_string(), VarKind::Number, Value::Num(0.0), None)],
            )]
            .into_iter()
            .collect(),
            HashMap::new(),
        ));
        let mut source = chance_source(1.0);
        source.id = "spawn".to_string();
        source.outcomes = vec![crate::sources::OutcomeDef {
            id: "create".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![Effect::CreateEntity {
                entity: "m1".to_string(),
                def_id: "machine".to_string(),
                values: HashMap::new(),
            }],
        }];
        let scenario = ScenarioDef {
            id: "spawn-run".to_string(),
            name: String::new(),
            source_id: "spawn".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: Some(FormulaOrValue::literal(1.0)),
            hours: None,
            attempts_per_hour: None,
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
            events: vec![],
        };
        let results = run_repeated_with_entities(
            &[source],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            RepeatedRuns {
                base_seed: 5,
                runs: 3,
            },
            entities.clone(),
        )
        .unwrap();
        assert_eq!(results.len(), 3);
        assert!(!entities.borrow().contains("m1"));
    }

    #[test]
    fn hours_duration_converts_to_attempts() {
        let scenario = ScenarioDef {
            id: "hours-run".to_string(),
            name: String::new(),
            source_id: "roll".to_string(),
            profile_id: None,
            inputs: HashMap::new(),
            track_variable: None,
            attempts: None,
            hours: Some(FormulaOrValue::literal(2.5)),
            attempts_per_hour: Some(FormulaOrValue::literal(100.0)),
            stop_conditions: vec![],
            steps: vec![],
            time_step: None,
            events: vec![],
            track_events: false,
            invariants: vec![],
            track_variables: vec![],
            clock_domain: None,
        };
        let mut rng = SeededRng::new(1);
        let result = run_scenario(
            &[chance_source(0.0)],
            &scenario,
            &[],
            &[],
            HashMap::new(),
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.attempts_done, 250);

        let fractional = ScenarioDef {
            hours: Some(FormulaOrValue::literal(0.5)),
            attempts_per_hour: Some(FormulaOrValue::literal(3.0)),
            ..scenario.clone()
        };
        let mut rng = SeededRng::new(1);
        assert!(
            run_scenario(
                &[chance_source(0.0)],
                &fractional,
                &[],
                &[],
                HashMap::new(),
                &mut rng,
            )
            .is_err()
        );
    }
}
