use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::dice::{DiceSpec, KeepMode, roll_dice};
use crate::error::{CoreError, Result};
use crate::formula::Value;
use crate::model::{Outcome as V1Outcome, QuantityRange, RewardTable, SelectionConfig};
use crate::ranges::{
    roll_binomial, roll_chance, roll_decimal_range, roll_exponential, roll_geometric,
    roll_integer_range, roll_normal, roll_poisson,
};
use crate::rng::SeededRng;
use crate::selection::attempt as v1_attempt;
use crate::variables::{EvalContext, FormulaOrValue, VarRole, VariableDef};

pub const MAX_TRIGGER_DEPTH: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    #[default]
    Chance,
    IntegerRange,
    DecimalRange,
    Dice,
    WeightedSingle,
    IndependentRolls,
    MultipleWeighted,
    Normal,
    Poisson,
    Exponential,
    Geometric,
    Binomial,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum GrantQuantity {
    Amount(FormulaOrValue),
    Range {
        min: FormulaOrValue,
        max: FormulaOrValue,
    },
}

impl GrantQuantity {
    pub fn amount(value: FormulaOrValue) -> Self {
        GrantQuantity::Amount(value)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    Add {
        variable: String,
        value: FormulaOrValue,
    },
    Subtract {
        variable: String,
        value: FormulaOrValue,
    },
    Multiply {
        variable: String,
        value: FormulaOrValue,
    },
    Set {
        variable: String,
        value: FormulaOrValue,
    },
    GrantItem {
        item: String,
        quantity: GrantQuantity,
    },
    ConsumeItem {
        item: String,
        quantity: GrantQuantity,
    },
    SellItem {
        item: String,
        quantity: GrantQuantity,
        variable: String,
        value: FormulaOrValue,
    },
    SellAllItems {
        variable: String,
        prices: Vec<SellPrice>,
    },
    SetEntityProperty {
        entity: String,
        property: String,
        value: FormulaOrValue,
    },
    AddEntityProperty {
        entity: String,
        property: String,
        value: FormulaOrValue,
    },
    CreateEntity {
        entity: String,
        def_id: String,
        #[serde(default)]
        values: HashMap<String, FormulaOrValue>,
    },
    DeleteEntity {
        entity: String,
    },
    Transfer {
        from: String,
        to: String,
        amount: FormulaOrValue,
    },
    CancelEvent {
        id: String,
    },
    TriggerSource {
        source: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SellPrice {
    pub item: String,
    pub value: FormulaOrValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeepDef {
    pub mode: KeepMode,
    pub count: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OutcomeDef {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<GrantQuantity>,
    #[serde(default)]
    pub effects: Vec<Effect>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub kind: SourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<FormulaOrValue>,
    #[serde(default, alias = "count", skip_serializing_if = "Option::is_none")]
    pub dice_count: Option<FormulaOrValue>,
    #[serde(default, alias = "sides", skip_serializing_if = "Option::is_none")]
    pub dice_sides: Option<FormulaOrValue>,
    #[serde(default, alias = "modifier", skip_serializing_if = "Option::is_none")]
    pub dice_modifier: Option<FormulaOrValue>,
    #[serde(default)]
    pub keep_mode: KeepMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<KeepDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draws: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draws_range: Option<crate::model::QuantityRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stddev: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<String>,
    #[serde(default)]
    pub outcomes: Vec<OutcomeDef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttemptOutcome {
    pub grants: Vec<(String, f64)>,
    pub success: bool,
    pub skipped: bool,
    pub roll_value: Option<f64>,
}

fn validation(source_id: &str, message: String) -> CoreError {
    CoreError::Validation(format!("source {source_id}: {message}"))
}

fn eval_num(
    ctx: &EvalContext,
    state: &HashMap<String, Value>,
    roll: &HashMap<String, Value>,
    source_id: &str,
    field: &FormulaOrValue,
) -> Result<f64> {
    let value = match field {
        FormulaOrValue::Literal(v) => {
            if v.is_finite() {
                Value::Num(*v)
            } else {
                return Err(validation(
                    source_id,
                    "numeric literal is not finite".to_string(),
                ));
            }
        }
        FormulaOrValue::Formula(text) => ctx
            .eval_dynamic(text, state, roll)
            .map_err(|e| validation(source_id, e.to_string()))?,
    };
    value.as_num().ok_or_else(|| {
        validation(
            source_id,
            format!("expected number, found {}", value.type_name()),
        )
    })
}

fn eval_bool(
    ctx: &EvalContext,
    state: &HashMap<String, Value>,
    roll: &HashMap<String, Value>,
    source_id: &str,
    text: &str,
) -> Result<bool> {
    let value = ctx
        .eval_dynamic(text, state, roll)
        .map_err(|e| validation(source_id, e.to_string()))?;
    value.as_bool().ok_or_else(|| {
        validation(
            source_id,
            format!("expected boolean, found {}", value.type_name()),
        )
    })
}

fn required<'a>(
    field: &'a Option<FormulaOrValue>,
    source_id: &str,
    name: &str,
) -> Result<&'a FormulaOrValue> {
    field
        .as_ref()
        .ok_or_else(|| validation(source_id, format!("missing {name} field")))
}

fn as_int(value: f64, source_id: &str, name: &str) -> Result<i64> {
    if value.fract() != 0.0 || value < i64::MIN as f64 || value > i64::MAX as f64 {
        return Err(validation(
            source_id,
            format!("{name} value {value} is not an integer in i64 range"),
        ));
    }
    Ok(value as i64)
}

const ROLL_NAMES: &[&str] = &[
    "roll_value",
    "roll_kept",
    "success",
    "critical_success",
    "critical_failure",
    "selected_outcome",
];

fn check_roll_references(
    source: &SourceDef,
    text: &str,
    allowed: &[&str],
    context: &str,
) -> Result<()> {
    let ast = crate::formula::parse(text)
        .map_err(|e| validation(&source.id, format!("{context} formula: {e}")))?;
    let mut referenced = Vec::new();
    crate::formula::collect_variables(&ast, &mut referenced);
    for name in &referenced {
        if ROLL_NAMES.contains(&name.as_str()) && !allowed.contains(&name.as_str()) {
            return Err(validation(
                &source.id,
                format!("{context} references {name}, which is not available for this source kind"),
            ));
        }
    }
    Ok(())
}

fn condition_references(condition: &str, names: &[&str]) -> bool {
    condition
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|token| names.contains(&token))
}

fn validate_source_fields(source: &SourceDef) -> Result<()> {
    match source.kind {
        SourceKind::Chance => {
            let probability = required(&source.probability, &source.id, "probability")?;
            if let FormulaOrValue::Literal(p) = probability
                && (!p.is_finite() || !(0.0..=1.0).contains(p))
            {
                return Err(validation(
                    &source.id,
                    format!("chance probability literal {p} outside [0, 1]"),
                ));
            }
        }
        SourceKind::IntegerRange | SourceKind::DecimalRange => {
            let min = required(&source.min, &source.id, "min")?;
            let max = required(&source.max, &source.id, "max")?;
            if let (FormulaOrValue::Literal(lo), FormulaOrValue::Literal(hi)) = (min, max)
                && lo > hi
            {
                return Err(validation(
                    &source.id,
                    format!("range min {lo} greater than max {hi}"),
                ));
            }
        }
        SourceKind::Dice => {
            let count = required(&source.dice_count, &source.id, "dice_count")?;
            let sides = required(&source.dice_sides, &source.id, "dice_sides")?;
            if let FormulaOrValue::Literal(v) = count
                && (v.fract() != 0.0 || *v < 1.0 || *v > 100.0)
            {
                return Err(validation(
                    &source.id,
                    format!("dice_count literal {v} outside 1..=100"),
                ));
            }
            if let FormulaOrValue::Literal(v) = sides
                && (v.fract() != 0.0 || *v < 2.0)
            {
                return Err(validation(
                    &source.id,
                    format!("dice_sides literal {v} below minimum 2"),
                ));
            }
            let needs_target = source.outcomes.iter().any(|o| {
                o.condition.as_deref().is_some_and(|c| {
                    condition_references(c, &["success", "critical_success", "critical_failure"])
                })
            });
            if needs_target && source.target.is_none() {
                return Err(validation(
                    &source.id,
                    "outcomes reference success but dice source has no target".to_string(),
                ));
            }
        }
        SourceKind::Geometric => {
            let p = required(&source.probability, &source.id, "probability")?;
            if let FormulaOrValue::Literal(v) = p
                && (!v.is_finite() || *v <= 0.0 || *v > 1.0)
            {
                return Err(validation(
                    &source.id,
                    format!("geometric probability literal {v} outside (0, 1]"),
                ));
            }
        }
        SourceKind::Binomial => {
            let n = required(&source.dice_count, &source.id, "dice_count")?;
            if let FormulaOrValue::Literal(v) = n
                && (v.fract() != 0.0 || *v < 0.0 || *v > u32::MAX as f64)
            {
                return Err(validation(
                    &source.id,
                    format!("binomial trials literal {v} must be a non-negative integer"),
                ));
            }
            let p = required(&source.probability, &source.id, "probability")?;
            if let FormulaOrValue::Literal(v) = p
                && (!v.is_finite() || !(0.0..=1.0).contains(v))
            {
                return Err(validation(
                    &source.id,
                    format!("binomial probability literal {v} outside [0, 1]"),
                ));
            }
        }
        SourceKind::Normal => {
            required(&source.mean, &source.id, "mean")?;
            let stddev = required(&source.stddev, &source.id, "stddev")?;
            if let FormulaOrValue::Literal(v) = stddev
                && (!v.is_finite() || *v < 0.0)
            {
                return Err(validation(
                    &source.id,
                    format!("normal stddev literal {v} must be finite and >= 0"),
                ));
            }
            if let Some(FormulaOrValue::Literal(v)) = &source.mean
                && !v.is_finite()
            {
                return Err(validation(
                    &source.id,
                    format!("normal mean literal {v} must be finite"),
                ));
            }
        }
        SourceKind::Poisson => {
            let mean = required(&source.mean, &source.id, "mean")?;
            if let FormulaOrValue::Literal(v) = mean
                && (!v.is_finite() || *v < 0.0)
            {
                return Err(validation(
                    &source.id,
                    format!("poisson lambda literal {v} must be finite and >= 0"),
                ));
            }
        }
        SourceKind::Exponential => {
            let rate = required(&source.rate, &source.id, "rate")?;
            if let FormulaOrValue::Literal(v) = rate
                && (!v.is_finite() || *v <= 0.0)
            {
                return Err(validation(
                    &source.id,
                    format!("exponential rate literal {v} must be finite and > 0"),
                ));
            }
        }
        SourceKind::WeightedSingle
        | SourceKind::IndependentRolls
        | SourceKind::MultipleWeighted => {
            for outcome in &source.outcomes {
                if outcome.enabled && outcome.item_id.is_none() {
                    return Err(validation(
                        &source.id,
                        format!("table outcome {} missing item_id", outcome.id),
                    ));
                }
            }
        }
    }
    for outcome in &source.outcomes {
        if outcome.enabled
            && let Some(FormulaOrValue::Literal(p)) = &outcome.probability
            && (!p.is_finite() || !(0.0..=1.0).contains(p))
        {
            return Err(validation(
                &source.id,
                format!(
                    "outcome {} probability literal {p} outside [0, 1]",
                    outcome.id
                ),
            ));
        }
    }
    if let Some(condition) = &source.condition {
        check_roll_references(source, condition, &[], "source condition")?;
    }
    let mut parameter_fields: Vec<&FormulaOrValue> = Vec::new();
    parameter_fields.extend(
        [
            &source.probability,
            &source.min,
            &source.max,
            &source.dice_count,
            &source.dice_sides,
            &source.dice_modifier,
            &source.target,
            &source.draws,
            &source.mean,
            &source.stddev,
            &source.rate,
        ]
        .into_iter()
        .flatten(),
    );
    for outcome in &source.outcomes {
        parameter_fields.extend(
            [&outcome.weight, &outcome.probability]
                .into_iter()
                .flatten(),
        );
    }
    for field in parameter_fields {
        if let FormulaOrValue::Formula(text) = field {
            check_roll_references(source, text, &[], "parameter")?;
        }
    }
    let allowed_roll_names: &[&str] = match source.kind {
        SourceKind::Chance => &["success"],
        SourceKind::IntegerRange
        | SourceKind::DecimalRange
        | SourceKind::Normal
        | SourceKind::Poisson
        | SourceKind::Exponential
        | SourceKind::Geometric
        | SourceKind::Binomial => &["roll_value", "success"],
        SourceKind::Dice => {
            if source.target.is_some() {
                &[
                    "roll_value",
                    "success",
                    "critical_success",
                    "critical_failure",
                ]
            } else {
                &["roll_value"]
            }
        }
        SourceKind::WeightedSingle
        | SourceKind::IndependentRolls
        | SourceKind::MultipleWeighted => &["success", "selected_outcome"],
    };
    for outcome in &source.outcomes {
        if let Some(condition) = &outcome.condition {
            check_roll_references(source, condition, allowed_roll_names, "outcome condition")?;
        }
        for effect in &outcome.effects {
            let fields: Vec<&FormulaOrValue> = match effect {
                Effect::Add { value, .. }
                | Effect::Subtract { value, .. }
                | Effect::Multiply { value, .. }
                | Effect::Set { value, .. } => vec![value],
                Effect::GrantItem { quantity, .. } | Effect::ConsumeItem { quantity, .. } => {
                    match quantity {
                        GrantQuantity::Amount(field) => vec![field],
                        GrantQuantity::Range { min, max } => vec![min, max],
                    }
                }
                Effect::SellItem {
                    quantity, value, ..
                } => match quantity {
                    GrantQuantity::Amount(field) => vec![field, value],
                    GrantQuantity::Range { min, max } => vec![min, max, value],
                },
                Effect::SellAllItems { prices, .. } => {
                    prices.iter().map(|price| &price.value).collect()
                }
                Effect::SetEntityProperty { value, .. }
                | Effect::AddEntityProperty { value, .. } => vec![value],
                Effect::CreateEntity { values, .. } => values.values().collect(),
                Effect::DeleteEntity { .. } | Effect::CancelEvent { .. } => Vec::new(),
                Effect::Transfer { amount, .. } => vec![amount],
                Effect::TriggerSource { .. } => Vec::new(),
            };
            for field in fields {
                if let FormulaOrValue::Formula(text) = field {
                    check_roll_references(source, text, allowed_roll_names, "effect")?;
                }
            }
        }
    }
    Ok(())
}

pub fn validate_sources(sources: &[SourceDef]) -> Result<()> {
    let mut ids = std::collections::HashSet::new();
    for (i, source) in sources.iter().enumerate() {
        if !ids.insert(source.id.clone()) {
            return Err(validation(
                &source.id,
                format!("project.sources[{i}].id: duplicate source id"),
            ));
        }
        validate_source_fields(source).map_err(|e| match e {
            CoreError::Validation(msg) => {
                CoreError::Validation(format!("project.sources[{i}]: {msg}"))
            }
            other => other,
        })?;
    }
    fn visit(
        id: &str,
        by_id: &HashMap<&str, &SourceDef>,
        stack: &mut Vec<String>,
        done: &mut std::collections::HashSet<String>,
    ) -> Result<()> {
        if done.contains(id) {
            return Ok(());
        }
        if stack.iter().any(|s| s == id) {
            return Err(validation(id, format!("trigger cycle involving {id}")));
        }
        let Some(source) = by_id.get(id) else {
            return Err(validation(id, "unknown source".to_string()));
        };
        stack.push(id.to_string());
        for outcome in &source.outcomes {
            for effect in &outcome.effects {
                if let Effect::TriggerSource { source: target } = effect {
                    visit(target, by_id, stack, done)?;
                }
            }
        }
        stack.pop();
        done.insert(id.to_string());
        Ok(())
    }
    let by_id: HashMap<&str, &SourceDef> = sources.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut stack = Vec::new();
    let mut done = std::collections::HashSet::new();
    for (i, source) in sources.iter().enumerate() {
        visit(&source.id, &by_id, &mut stack, &mut done).map_err(|e| match e {
            CoreError::Validation(msg) => {
                CoreError::Validation(format!("project.sources[{i}]: {msg}"))
            }
            other => other,
        })?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn attempt_source(
    sources: &[SourceDef],
    entry_id: &str,
    ctx: &EvalContext,
    state: &mut HashMap<String, Value>,
    rng: &mut SeededRng,
    inventory: &mut std::collections::BTreeMap<String, f64>,
    stream_counters: &mut HashMap<String, u64>,
    root_seed: u64,
) -> Result<AttemptOutcome> {
    attempt_inner(
        sources,
        entry_id,
        ctx,
        state,
        rng,
        0,
        inventory,
        stream_counters,
        root_seed,
    )
}

fn names_read_state(
    names: &[String],
    defs: &[VariableDef],
    visited: &mut std::collections::HashSet<String>,
) -> bool {
    for name in names {
        if !visited.insert(name.clone()) {
            continue;
        }
        let Some(def) = defs.iter().find(|d| &d.id == name) else {
            continue;
        };
        if def.role == VarRole::State {
            return true;
        }
        if def.role == VarRole::Derived
            && let Some(formula) = &def.formula
            && let Ok(ast) = crate::formula::parse(formula)
        {
            let mut inner = Vec::new();
            crate::formula::collect_variables(&ast, &mut inner);
            if names_read_state(&inner, defs, visited) {
                return true;
            }
        }
    }
    false
}

fn field_reads_state(field: &FormulaOrValue, defs: &[VariableDef]) -> bool {
    let FormulaOrValue::Formula(text) = field else {
        return false;
    };
    let Ok(ast) = crate::formula::parse(text) else {
        return false;
    };
    let mut vars = Vec::new();
    crate::formula::collect_variables(&ast, &mut vars);
    names_read_state(&vars, defs, &mut std::collections::HashSet::new())
}

fn text_reads_state(text: &str, defs: &[VariableDef]) -> bool {
    field_reads_state(&FormulaOrValue::formula(text), defs)
}

fn unsupported_exact(entry_id: &str, reason: &str) -> CoreError {
    CoreError::Unsupported(format!(
        "exact success probability for source {entry_id}: {reason}"
    ))
}

pub fn exact_source_success_probability(
    sources: &[SourceDef],
    entry_id: &str,
    defs: &[VariableDef],
    ctx: &EvalContext,
) -> Result<f64> {
    let source = sources
        .iter()
        .find(|s| s.id == entry_id)
        .ok_or_else(|| validation(entry_id, "unknown source".to_string()))?;
    let empty_state: HashMap<String, Value> = HashMap::new();
    let empty_roll: HashMap<String, Value> = HashMap::new();
    if let Some(condition) = &source.condition {
        if text_reads_state(condition, defs) {
            return Err(unsupported_exact(entry_id, "condition reads state"));
        }
        if !eval_bool(ctx, &empty_state, &empty_roll, entry_id, condition)? {
            return Ok(0.0);
        }
    }
    match source.kind {
        SourceKind::Chance => {
            let field = required(&source.probability, entry_id, "probability")?;
            if field_reads_state(field, defs) {
                return Err(unsupported_exact(entry_id, "probability reads state"));
            }
            let p = eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(validation(
                    entry_id,
                    format!("chance probability {p} outside [0, 1]"),
                ));
            }
            Ok(p)
        }
        SourceKind::IntegerRange | SourceKind::DecimalRange => {
            let mut bounds = Vec::new();
            for field in [&source.min, &source.max] {
                let field = required(field, entry_id, "range bound")?;
                if field_reads_state(field, defs) {
                    return Err(unsupported_exact(entry_id, "range bounds read state"));
                }
                bounds.push(eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?);
            }
            validate_range_bounds(entry_id, source.kind, bounds[0], bounds[1])?;
            Ok(1.0)
        }
        SourceKind::Normal
        | SourceKind::Poisson
        | SourceKind::Exponential
        | SourceKind::Geometric
        | SourceKind::Binomial => {
            for (field, name) in [
                (&source.mean, "mean"),
                (&source.stddev, "stddev"),
                (&source.rate, "rate"),
                (&source.probability, "probability"),
                (&source.dice_count, "dice_count"),
            ] {
                if let Some(field) = field {
                    if field_reads_state(field, defs) {
                        return Err(unsupported_exact(entry_id, name));
                    }
                    eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
                }
            }
            Ok(1.0)
        }
        SourceKind::Dice => {
            let resolve_int = |field: &FormulaOrValue, name: &str| -> Result<i64> {
                if field_reads_state(field, defs) {
                    return Err(unsupported_exact(entry_id, &format!("{name} reads state")));
                }
                as_int(
                    eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?,
                    entry_id,
                    name,
                )
            };
            let count_f = required(&source.dice_count, entry_id, "dice_count")?;
            let sides_f = required(&source.dice_sides, entry_id, "dice_sides")?;
            let count = resolve_int(count_f, "dice_count")?;
            let sides = resolve_int(sides_f, "dice_sides")?;
            let modifier = match &source.dice_modifier {
                Some(field) => resolve_int(field, "dice_modifier")?,
                None => 0,
            };
            let target_field = required(&source.target, entry_id, "target")?;
            let target = resolve_int(target_field, "target")?;
            if count < 0 || count > u32::MAX as i64 || sides < 0 || sides > u32::MAX as i64 {
                return Err(validation(
                    entry_id,
                    "dice count/sides out of range".to_string(),
                ));
            }
            let mut spec = DiceSpec::new(count as u32, sides as u32, modifier);
            spec.keep_mode = source
                .keep
                .as_ref()
                .map(|k| k.mode)
                .unwrap_or(source.keep_mode);
            spec.keep_count = source
                .keep
                .as_ref()
                .map(|k| k.count)
                .unwrap_or_else(|| source.keep_count.unwrap_or(count as u32));
            spec.target = Some(target);
            crate::dice::exact_success_probability(&spec).map_err(|e| exact_map_err(e, entry_id))
        }
        SourceKind::WeightedSingle => {
            let Some(table) = table_for_exact(sources, entry_id, defs, ctx)? else {
                return Ok(0.0);
            };
            if table.outcomes.iter().any(|o| o.enabled && o.weight > 0.0) {
                Ok(1.0)
            } else {
                Err(unsupported_exact(
                    entry_id,
                    "no enabled outcome with positive weight",
                ))
            }
        }
        SourceKind::IndependentRolls => {
            let Some(table) = table_for_exact(sources, entry_id, defs, ctx)? else {
                return Ok(0.0);
            };
            let mut none_probability = 1.0f64;
            for outcome in &table.outcomes {
                if !outcome.enabled {
                    continue;
                }
                let p = outcome.probability.ok_or_else(|| {
                    validation(
                        entry_id,
                        "independent outcome missing probability".to_string(),
                    )
                })?;
                if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                    return Err(validation(
                        entry_id,
                        format!("independent probability {p} outside [0, 1]"),
                    ));
                }
                none_probability *= 1.0 - p;
            }
            Ok(1.0 - none_probability)
        }
        SourceKind::MultipleWeighted => {
            let Some(table) = table_for_exact(sources, entry_id, defs, ctx)? else {
                return Ok(0.0);
            };
            let SelectionConfig::MultipleWeighted { draws, .. } = table.selection else {
                return Err(unsupported_exact(
                    entry_id,
                    "selection is not multiple-weighted",
                ));
            };
            if !table.outcomes.iter().any(|o| o.enabled && o.weight > 0.0) {
                return Err(unsupported_exact(
                    entry_id,
                    "no enabled outcome with positive weight",
                ));
            }
            if draws.min >= 1 {
                Ok(1.0)
            } else if draws.max == 0 {
                Ok(0.0)
            } else {
                let span = f64::from(draws.max - draws.min + 1);
                Ok(f64::from(draws.max - draws.min) / span)
            }
        }
    }
}

pub fn exact_expected_attempts_chance(
    sources: &[SourceDef],
    entry_id: &str,
    defs: &[VariableDef],
    ctx: &EvalContext,
) -> Result<f64> {
    let source = sources
        .iter()
        .find(|s| s.id == entry_id)
        .ok_or_else(|| validation(entry_id, "unknown source".to_string()))?;
    if source.kind != SourceKind::Chance {
        return Err(unsupported_exact(
            entry_id,
            "expected attempts is only defined for chance sources",
        ));
    }
    let empty_state: HashMap<String, Value> = HashMap::new();
    let empty_roll: HashMap<String, Value> = HashMap::new();
    if let Some(condition) = &source.condition {
        if text_reads_state(condition, defs) {
            return Err(unsupported_exact(entry_id, "condition reads state"));
        }
        if !eval_bool(ctx, &empty_state, &empty_roll, entry_id, condition)? {
            return Err(unsupported_exact(entry_id, "condition is false"));
        }
    }
    let field = required(&source.probability, entry_id, "probability")?;
    if field_reads_state(field, defs) {
        return Err(unsupported_exact(entry_id, "probability reads state"));
    }
    let p = eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
    if !p.is_finite() || !(0.0..=1.0).contains(&p) {
        return Err(validation(
            entry_id,
            format!("chance probability {p} outside [0, 1]"),
        ));
    }
    if p == 0.0 {
        return Err(unsupported_exact(entry_id, "probability is zero"));
    }
    Ok(1.0 / p)
}

pub fn exact_expected_roll_value(
    sources: &[SourceDef],
    entry_id: &str,
    defs: &[VariableDef],
    ctx: &EvalContext,
) -> Result<f64> {
    let source = sources
        .iter()
        .find(|s| s.id == entry_id)
        .ok_or_else(|| validation(entry_id, "unknown source".to_string()))?;
    let empty_state: HashMap<String, Value> = HashMap::new();
    let empty_roll: HashMap<String, Value> = HashMap::new();
    if let Some(condition) = &source.condition {
        if text_reads_state(condition, defs) {
            return Err(unsupported_exact(entry_id, "condition reads state"));
        }
        if !eval_bool(ctx, &empty_state, &empty_roll, entry_id, condition)? {
            return Ok(0.0);
        }
    }
    match source.kind {
        SourceKind::Chance => {
            let field = required(&source.probability, entry_id, "probability")?;
            if field_reads_state(field, defs) {
                return Err(unsupported_exact(entry_id, "probability reads state"));
            }
            let p = eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(validation(
                    entry_id,
                    format!("chance probability {p} outside [0, 1]"),
                ));
            }
            Ok(p)
        }
        SourceKind::IntegerRange | SourceKind::DecimalRange => {
            let bounds: Vec<f64> = [&source.min, &source.max]
                .iter()
                .map(|field| -> Result<f64> {
                    let field = required(field, entry_id, "range bound")?;
                    if field_reads_state(field, defs) {
                        return Err(unsupported_exact(entry_id, "range bounds read state"));
                    }
                    eval_num(ctx, &empty_state, &empty_roll, entry_id, field)
                })
                .collect::<Result<Vec<f64>>>()?;
            validate_range_bounds(entry_id, source.kind, bounds[0], bounds[1])?;
            Ok(bounds[0] * 0.5 + bounds[1] * 0.5)
        }
        SourceKind::Normal => {
            let mean_f = required(&source.mean, entry_id, "mean")?;
            let stddev_f = required(&source.stddev, entry_id, "stddev")?;
            if field_reads_state(mean_f, defs) || field_reads_state(stddev_f, defs) {
                return Err(unsupported_exact(entry_id, "normal parameters read state"));
            }
            let mean = eval_num(ctx, &empty_state, &empty_roll, entry_id, mean_f)?;
            let stddev = eval_num(ctx, &empty_state, &empty_roll, entry_id, stddev_f)?;
            roll_normal(mean, stddev, &mut SeededRng::new(0))
                .map_err(|e| validation(entry_id, e.to_string()))?;
            Ok(mean)
        }
        SourceKind::Poisson => {
            let field = required(&source.mean, entry_id, "mean")?;
            if field_reads_state(field, defs) {
                return Err(unsupported_exact(entry_id, "poisson lambda reads state"));
            }
            let lambda = eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
            if !lambda.is_finite() || lambda < 0.0 {
                return Err(validation(
                    entry_id,
                    format!("poisson lambda {lambda} must be finite and >= 0"),
                ));
            }
            Ok(lambda)
        }
        SourceKind::Exponential => {
            let field = required(&source.rate, entry_id, "rate")?;
            if field_reads_state(field, defs) {
                return Err(unsupported_exact(entry_id, "exponential rate reads state"));
            }
            let rate = eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
            if !rate.is_finite() || rate <= 0.0 {
                return Err(validation(
                    entry_id,
                    format!("exponential rate {rate} must be finite and > 0"),
                ));
            }
            Ok(1.0 / rate)
        }
        SourceKind::Geometric => {
            let field = required(&source.probability, entry_id, "probability")?;
            if field_reads_state(field, defs) {
                return Err(unsupported_exact(
                    entry_id,
                    "geometric probability reads state",
                ));
            }
            let p = eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?;
            if !p.is_finite() || p <= 0.0 || p > 1.0 {
                return Err(validation(
                    entry_id,
                    format!("geometric probability {p} must be in (0, 1]"),
                ));
            }
            Ok((1.0 - p) / p)
        }
        SourceKind::Binomial => {
            let count_f = required(&source.dice_count, entry_id, "dice_count")?;
            let prob_f = required(&source.probability, entry_id, "probability")?;
            if field_reads_state(count_f, defs) || field_reads_state(prob_f, defs) {
                return Err(unsupported_exact(
                    entry_id,
                    "binomial parameters read state",
                ));
            }
            let trials = as_int(
                eval_num(ctx, &empty_state, &empty_roll, entry_id, count_f)?,
                entry_id,
                "dice_count",
            )?;
            let p = eval_num(ctx, &empty_state, &empty_roll, entry_id, prob_f)?;
            if trials < 0 || !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(validation(
                    entry_id,
                    format!("binomial parameters invalid (trials {trials}, p {p})"),
                ));
            }
            Ok(trials as f64 * p)
        }
        SourceKind::Dice => {
            let resolve_int = |field: &FormulaOrValue, name: &str| -> Result<i64> {
                if field_reads_state(field, defs) {
                    return Err(unsupported_exact(entry_id, &format!("{name} reads state")));
                }
                as_int(
                    eval_num(ctx, &empty_state, &empty_roll, entry_id, field)?,
                    entry_id,
                    name,
                )
            };
            let count_f = required(&source.dice_count, entry_id, "dice_count")?;
            let sides_f = required(&source.dice_sides, entry_id, "dice_sides")?;
            let count = resolve_int(count_f, "dice_count")?;
            let sides = resolve_int(sides_f, "dice_sides")?;
            let modifier = match &source.dice_modifier {
                Some(field) => resolve_int(field, "dice_modifier")?,
                None => 0,
            };
            if count < 0 || count > u32::MAX as i64 || sides < 0 || sides > u32::MAX as i64 {
                return Err(validation(
                    entry_id,
                    "dice count/sides out of range".to_string(),
                ));
            }
            let mut spec = DiceSpec::new(count as u32, sides as u32, modifier);
            spec.keep_mode = source
                .keep
                .as_ref()
                .map(|k| k.mode)
                .unwrap_or(source.keep_mode);
            spec.keep_count = source
                .keep
                .as_ref()
                .map(|k| k.count)
                .unwrap_or_else(|| source.keep_count.unwrap_or(count as u32));
            crate::dice::exact_expected_total(&spec).map_err(|e| exact_map_err(e, entry_id))
        }
        SourceKind::WeightedSingle
        | SourceKind::IndependentRolls
        | SourceKind::MultipleWeighted => Err(unsupported_exact(
            entry_id,
            "table sources have no single roll value",
        )),
    }
}

fn validate_range_bounds(entry_id: &str, kind: SourceKind, lo: f64, hi: f64) -> Result<()> {
    if !lo.is_finite() || !hi.is_finite() || lo > hi {
        return Err(validation(
            entry_id,
            format!("range bounds {lo}..{hi} are not finite or are inverted"),
        ));
    }
    if kind == SourceKind::IntegerRange {
        as_int(lo, entry_id, "min")?;
        as_int(hi, entry_id, "max")?;
    }
    Ok(())
}

fn exact_map_err(error: CoreError, entry_id: &str) -> CoreError {
    match error {
        CoreError::Unsupported(message) => CoreError::Unsupported(message),
        other => validation(entry_id, other.to_string()),
    }
}

fn table_for_exact(
    sources: &[SourceDef],
    entry_id: &str,
    defs: &[VariableDef],
    ctx: &EvalContext,
) -> Result<Option<RewardTable>> {
    let source = sources
        .iter()
        .find(|s| s.id == entry_id)
        .ok_or_else(|| validation(entry_id, "unknown source".to_string()))?;
    match source.kind {
        SourceKind::WeightedSingle
        | SourceKind::IndependentRolls
        | SourceKind::MultipleWeighted => {}
        _ => {
            return Err(validation(
                entry_id,
                "exact table query requires a table source kind".to_string(),
            ));
        }
    }
    for outcome in &source.outcomes {
        if !outcome.enabled {
            continue;
        }
        if !outcome.effects.is_empty() {
            return Err(unsupported_exact(
                entry_id,
                "outcome effects are not accounted for in exact table queries",
            ));
        }
        for field in [&outcome.weight, &outcome.probability] {
            if let Some(field) = field
                && field_reads_state(field, defs)
            {
                return Err(unsupported_exact(
                    entry_id,
                    "outcome weight/probability reads state",
                ));
            }
        }
        let quantity_fields: Vec<&FormulaOrValue> = match &outcome.quantity {
            Some(GrantQuantity::Amount(field)) => vec![field],
            Some(GrantQuantity::Range { min, max }) => vec![min, max],
            None => Vec::new(),
        };
        for field in quantity_fields {
            if field_reads_state(field, defs) {
                return Err(unsupported_exact(entry_id, "outcome quantity reads state"));
            }
        }
    }
    if let Some(draws) = &source.draws
        && field_reads_state(draws, defs)
    {
        return Err(unsupported_exact(entry_id, "draws reads state"));
    }
    let empty_state: HashMap<String, Value> = HashMap::new();
    let empty_roll: HashMap<String, Value> = HashMap::new();
    if let Some(condition) = &source.condition {
        if text_reads_state(condition, defs) {
            return Err(unsupported_exact(entry_id, "condition reads state"));
        }
        if !eval_bool(ctx, &empty_state, &empty_roll, entry_id, condition)? {
            return Ok(None);
        }
    }
    Ok(Some(build_reward_table(
        source,
        ctx,
        &empty_state,
        &empty_roll,
        entry_id,
    )?))
}

pub fn exact_table_item_probability(
    sources: &[SourceDef],
    entry_id: &str,
    item_id: &str,
    defs: &[VariableDef],
    ctx: &EvalContext,
) -> Result<f64> {
    let Some(table) = table_for_exact(sources, entry_id, defs, ctx)? else {
        return Ok(0.0);
    };
    crate::exact::item_probability(&table, item_id).map_err(|e| exact_map_err(e, entry_id))
}

pub fn exact_table_expected_quantity(
    sources: &[SourceDef],
    entry_id: &str,
    item_id: &str,
    defs: &[VariableDef],
    ctx: &EvalContext,
) -> Result<f64> {
    let Some(table) = table_for_exact(sources, entry_id, defs, ctx)? else {
        return Ok(0.0);
    };
    crate::exact::expected_item_quantity(&table, item_id).map_err(|e| exact_map_err(e, entry_id))
}

fn build_reward_table(
    source: &SourceDef,
    ctx: &EvalContext,
    state: &HashMap<String, Value>,
    roll: &HashMap<String, Value>,
    entry_id: &str,
) -> Result<RewardTable> {
    let mut v1_outcomes = Vec::new();
    for outcome in &source.outcomes {
        if !outcome.enabled {
            continue;
        }
        let Some(item_id) = &outcome.item_id else {
            return Err(validation(
                entry_id,
                format!("table outcome {} missing item_id", outcome.id),
            ));
        };
        let weight = match &outcome.weight {
            Some(field) => eval_num(ctx, state, roll, entry_id, field)?,
            None => 1.0,
        };
        let probability = match &outcome.probability {
            Some(field) => Some(eval_num(ctx, state, roll, entry_id, field)?),
            None => None,
        };
        let quantity = match &outcome.quantity {
            None => QuantityRange { min: 1, max: 1 },
            Some(GrantQuantity::Amount(field)) => {
                let n = as_int(
                    eval_num(ctx, state, roll, entry_id, field)?,
                    entry_id,
                    "quantity",
                )?;
                if n < 0 || n > u32::MAX as i64 {
                    return Err(validation(
                        entry_id,
                        format!("outcome {} quantity {n} outside 0..=u32::MAX", outcome.id),
                    ));
                }
                QuantityRange {
                    min: n as u32,
                    max: n as u32,
                }
            }
            Some(GrantQuantity::Range { min, max }) => {
                let lo = as_int(
                    eval_num(ctx, state, roll, entry_id, min)?,
                    entry_id,
                    "quantity min",
                )?;
                let hi = as_int(
                    eval_num(ctx, state, roll, entry_id, max)?,
                    entry_id,
                    "quantity max",
                )?;
                if lo < 0 || hi < lo || hi > u32::MAX as i64 {
                    return Err(validation(
                        entry_id,
                        format!(
                            "outcome {} quantity range {lo}..{hi} is invalid",
                            outcome.id
                        ),
                    ));
                }
                QuantityRange {
                    min: lo as u32,
                    max: hi as u32,
                }
            }
        };
        v1_outcomes.push(V1Outcome {
            id: outcome.id.clone(),
            item_id: item_id.clone(),
            weight,
            probability,
            quantity,
            enabled: true,
        });
    }
    let selection = match source.kind {
        SourceKind::WeightedSingle => SelectionConfig::WeightedSingle,
        SourceKind::IndependentRolls => SelectionConfig::IndependentRolls,
        _ => {
            let draws = match &source.draws_range {
                Some(range) => *range,
                None => match &source.draws {
                    Some(field) => {
                        let n = as_int(
                            eval_num(ctx, state, roll, entry_id, field)?,
                            entry_id,
                            "draws",
                        )?;
                        if n < 0 || n > u32::MAX as i64 {
                            return Err(validation(
                                entry_id,
                                "draws must be between 0 and u32::MAX".to_string(),
                            ));
                        }
                        QuantityRange {
                            min: n as u32,
                            max: n as u32,
                        }
                    }
                    None => QuantityRange { min: 1, max: 1 },
                },
            };
            SelectionConfig::MultipleWeighted {
                draws,
                replacement: source.replacement.unwrap_or(false),
            }
        }
    };
    let table = RewardTable {
        id: source.id.clone(),
        name: source.id.clone(),
        selection,
        outcomes: v1_outcomes,
    };
    Ok(table)
}

#[allow(clippy::too_many_arguments)]
fn attempt_inner(
    sources: &[SourceDef],
    entry_id: &str,
    ctx: &EvalContext,
    state: &mut HashMap<String, Value>,
    rng: &mut SeededRng,
    depth: usize,
    inventory: &mut std::collections::BTreeMap<String, f64>,
    stream_counters: &mut HashMap<String, u64>,
    root_seed: u64,
) -> Result<AttemptOutcome> {
    if depth > MAX_TRIGGER_DEPTH {
        return Err(validation(
            entry_id,
            format!("trigger depth exceeds {MAX_TRIGGER_DEPTH}"),
        ));
    }
    let source = sources
        .iter()
        .find(|s| s.id == entry_id)
        .ok_or_else(|| validation(entry_id, "unknown source".to_string()))?;
    let empty_roll: HashMap<String, Value> = HashMap::new();
    if let Some(condition) = &source.condition
        && !eval_bool(ctx, state, &empty_roll, entry_id, condition)?
    {
        return Ok(AttemptOutcome {
            grants: Vec::new(),
            success: false,
            skipped: true,
            roll_value: None,
        });
    }

    let mut stream_rng_storage: Option<SeededRng>;
    let rng: &mut SeededRng = match &source.stream {
        Some(name) => {
            let counter = stream_counters.entry(name.clone()).or_insert(0);
            let seed = crate::rng::derived_stream_seed(root_seed, name, *counter);
            *counter += 1;
            stream_rng_storage = Some(SeededRng::new(seed));
            stream_rng_storage.as_mut().expect("stream rng just set")
        }
        None => rng,
    };

    let mut roll: HashMap<String, Value> = HashMap::new();
    let (success, roll_value, table_grants, selected_ids) = match source.kind {
        SourceKind::Chance => {
            let p = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.probability, entry_id, "probability")?,
            )?;
            let rolled = roll_chance(p, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("success".to_string(), Value::Bool(rolled));
            (
                rolled,
                Some(if rolled { 1.0 } else { 0.0 }),
                Vec::new(),
                Vec::new(),
            )
        }
        SourceKind::IntegerRange => {
            let min = as_int(
                eval_num(
                    ctx,
                    state,
                    &roll,
                    entry_id,
                    required(&source.min, entry_id, "min")?,
                )?,
                entry_id,
                "min",
            )?;
            let max = as_int(
                eval_num(
                    ctx,
                    state,
                    &roll,
                    entry_id,
                    required(&source.max, entry_id, "max")?,
                )?,
                entry_id,
                "max",
            )?;
            let value = roll_integer_range(min, max, rng)
                .map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value as f64));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value as f64), Vec::new(), Vec::new())
        }
        SourceKind::DecimalRange => {
            let min = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.min, entry_id, "min")?,
            )?;
            let max = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.max, entry_id, "max")?,
            )?;
            let value = roll_decimal_range(min, max, rng)
                .map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value), Vec::new(), Vec::new())
        }
        SourceKind::Normal => {
            let mean = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.mean, entry_id, "mean")?,
            )?;
            let stddev = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.stddev, entry_id, "stddev")?,
            )?;
            let value =
                roll_normal(mean, stddev, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value), Vec::new(), Vec::new())
        }
        SourceKind::Poisson => {
            let lambda = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.mean, entry_id, "mean")?,
            )?;
            let value =
                roll_poisson(lambda, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value as f64));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value as f64), Vec::new(), Vec::new())
        }
        SourceKind::Exponential => {
            let rate = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.rate, entry_id, "rate")?,
            )?;
            let value =
                roll_exponential(rate, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value), Vec::new(), Vec::new())
        }
        SourceKind::Geometric => {
            let p = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.probability, entry_id, "probability")?,
            )?;
            let value = roll_geometric(p, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value as f64));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value as f64), Vec::new(), Vec::new())
        }
        SourceKind::Binomial => {
            let trials = as_int(
                eval_num(
                    ctx,
                    state,
                    &roll,
                    entry_id,
                    required(&source.dice_count, entry_id, "dice_count")?,
                )?,
                entry_id,
                "dice_count",
            )?;
            if trials < 0 || trials > u32::MAX as i64 {
                return Err(validation(
                    entry_id,
                    format!("binomial trials {trials} outside supported range"),
                ));
            }
            let p = eval_num(
                ctx,
                state,
                &roll,
                entry_id,
                required(&source.probability, entry_id, "probability")?,
            )?;
            let value = roll_binomial(trials as u32, p, rng)
                .map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(value as f64));
            roll.insert("success".to_string(), Value::Bool(true));
            (true, Some(value as f64), Vec::new(), Vec::new())
        }
        SourceKind::Dice => {
            let count = as_int(
                eval_num(
                    ctx,
                    state,
                    &roll,
                    entry_id,
                    required(&source.dice_count, entry_id, "dice_count")?,
                )?,
                entry_id,
                "dice_count",
            )?;
            let sides = as_int(
                eval_num(
                    ctx,
                    state,
                    &roll,
                    entry_id,
                    required(&source.dice_sides, entry_id, "dice_sides")?,
                )?,
                entry_id,
                "dice_sides",
            )?;
            let modifier = match &source.dice_modifier {
                Some(field) => as_int(
                    eval_num(ctx, state, &roll, entry_id, field)?,
                    entry_id,
                    "dice_modifier",
                )?,
                None => 0,
            };
            if count < 0 || count > u32::MAX as i64 || sides < 0 || sides > u32::MAX as i64 {
                return Err(validation(
                    entry_id,
                    "dice count/sides out of range".to_string(),
                ));
            }
            let mut spec = DiceSpec::new(count as u32, sides as u32, modifier);
            spec.keep_mode = source
                .keep
                .as_ref()
                .map(|k| k.mode)
                .unwrap_or(source.keep_mode);
            spec.keep_count = source
                .keep
                .as_ref()
                .map(|k| k.count)
                .unwrap_or_else(|| source.keep_count.unwrap_or(count as u32));
            if let Some(target_field) = &source.target {
                spec.target = Some(as_int(
                    eval_num(ctx, state, &roll, entry_id, target_field)?,
                    entry_id,
                    "target",
                )?);
            }
            let rolled = roll_dice(&spec, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            roll.insert("roll_value".to_string(), Value::Num(rolled.total as f64));
            if let Some(s) = rolled.success {
                roll.insert("success".to_string(), Value::Bool(s));
            }
            roll.insert(
                "critical_success".to_string(),
                Value::Bool(rolled.critical_success),
            );
            roll.insert(
                "critical_failure".to_string(),
                Value::Bool(rolled.critical_failure),
            );
            (
                rolled.success.unwrap_or(false),
                Some(rolled.total as f64),
                Vec::new(),
                Vec::new(),
            )
        }
        SourceKind::WeightedSingle
        | SourceKind::IndependentRolls
        | SourceKind::MultipleWeighted => {
            let table = build_reward_table(source, ctx, state, &roll, entry_id)?;
            let grants =
                v1_attempt(&table, rng).map_err(|e| validation(entry_id, e.to_string()))?;
            let table_success = !grants.is_empty();
            roll.insert("success".to_string(), Value::Bool(table_success));
            if let Some(first) = grants.first() {
                roll.insert(
                    "selected_outcome".to_string(),
                    Value::Choice(first.outcome_id.clone()),
                );
            }
            let selected_set: std::collections::HashSet<&str> =
                grants.iter().map(|g| g.outcome_id.as_str()).collect();
            let mut fired_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
            for outcome in &source.outcomes {
                if !selected_set.contains(outcome.id.as_str()) {
                    continue;
                }
                let fires = match &outcome.condition {
                    None => true,
                    Some(condition) => eval_bool(ctx, state, &roll, entry_id, condition)?,
                };
                if fires {
                    fired_ids.insert(outcome.id.clone());
                }
            }
            let pairs: Vec<(String, f64)> = grants
                .iter()
                .filter(|g| fired_ids.contains(&g.outcome_id))
                .map(|g| (g.item_id.clone(), f64::from(g.quantity)))
                .collect();
            let ids: Vec<String> = grants.iter().map(|g| g.outcome_id.clone()).collect();
            (!pairs.is_empty(), None, pairs, ids)
        }
    };

    let mut run = AttemptRun {
        sources,
        ctx,
        rng,
        depth,
        inventory,
        stream_counters,
        root_seed,
        entities: ctx.entities_rc(),
        scheduler: ctx.scheduler_rc(),
    };
    let is_table = matches!(
        source.kind,
        SourceKind::WeightedSingle | SourceKind::IndependentRolls | SourceKind::MultipleWeighted
    );
    let mut grants: Vec<(String, f64)> = table_grants;
    for (item, qty) in &grants {
        *run.inventory.entry(item.clone()).or_insert(0.0) += qty;
    }
    for outcome in &source.outcomes {
        if !outcome.enabled {
            continue;
        }
        let fires = match &outcome.condition {
            Some(condition) => eval_bool(ctx, state, &roll, entry_id, condition)?,
            None => true,
        };
        if !fires {
            continue;
        }
        if is_table && !selected_ids.iter().any(|id| id == &outcome.id) {
            continue;
        }
        let state_snapshot = state.clone();
        let inventory_snapshot = run.inventory.clone();
        let entities_snapshot = run.entities.borrow().clone();
        let scheduler_snapshot = run
            .scheduler
            .as_ref()
            .map(|scheduler| scheduler.borrow().clone());
        let grants_len = grants.len();
        for effect in &outcome.effects {
            if let Err(error) = apply_effect(effect, entry_id, &mut run, state, &roll, &mut grants)
            {
                *state = state_snapshot;
                *run.inventory = inventory_snapshot;
                *run.entities.borrow_mut() = entities_snapshot;
                if let (Some(scheduler), Some(snapshot)) = (&run.scheduler, &scheduler_snapshot) {
                    *scheduler.borrow_mut() = snapshot.clone();
                }
                grants.truncate(grants_len);
                return Err(error);
            }
        }
    }

    Ok(AttemptOutcome {
        grants,
        success,
        skipped: false,
        roll_value,
    })
}

pub(crate) struct AttemptRun<'a> {
    pub(crate) sources: &'a [SourceDef],
    pub(crate) ctx: &'a EvalContext,
    pub(crate) rng: &'a mut SeededRng,
    pub(crate) depth: usize,
    pub(crate) inventory: &'a mut std::collections::BTreeMap<String, f64>,
    pub(crate) stream_counters: &'a mut HashMap<String, u64>,
    pub(crate) root_seed: u64,
    pub(crate) entities: crate::variables::SharedEntities,
    pub(crate) scheduler: Option<std::rc::Rc<std::cell::RefCell<crate::scheduler::Scheduler>>>,
}

fn resolve_grant_quantity(
    run: &mut AttemptRun,
    source_id: &str,
    state: &HashMap<String, Value>,
    roll: &HashMap<String, Value>,
    quantity: &GrantQuantity,
) -> Result<f64> {
    let ctx = run.ctx;
    let qty = match quantity {
        GrantQuantity::Amount(field) => eval_num(ctx, state, roll, source_id, field)?,
        GrantQuantity::Range { min, max } => {
            let lo = as_int(
                eval_num(ctx, state, roll, source_id, min)?,
                source_id,
                "grant quantity min",
            )?;
            let hi = as_int(
                eval_num(ctx, state, roll, source_id, max)?,
                source_id,
                "grant quantity max",
            )?;
            roll_integer_range(lo, hi, run.rng).map_err(|e| validation(source_id, e.to_string()))?
                as f64
        }
    };
    if !qty.is_finite() || qty < 0.0 {
        return Err(validation(
            source_id,
            format!("quantity {qty} is negative or not finite"),
        ));
    }
    Ok(qty)
}

fn consume_from_inventory(
    run: &mut AttemptRun,
    source_id: &str,
    item: &str,
    qty: f64,
) -> Result<()> {
    let held = run.inventory.get(item).copied().unwrap_or(0.0);
    if qty > held {
        return Err(validation(
            source_id,
            format!("insufficient {item}: have {held}, need {qty}"),
        ));
    }
    let next = held - qty;
    if next <= 0.0 {
        run.inventory.remove(item);
    } else {
        run.inventory.insert(item.to_string(), next);
    }
    Ok(())
}

pub(crate) fn apply_effect(
    effect: &Effect,
    source_id: &str,
    run: &mut AttemptRun,
    state: &mut HashMap<String, Value>,
    roll: &HashMap<String, Value>,
    grants: &mut Vec<(String, f64)>,
) -> Result<()> {
    let ctx = run.ctx;
    match effect {
        Effect::Add { variable, value }
        | Effect::Subtract { variable, value }
        | Effect::Multiply { variable, value }
        | Effect::Set { variable, value } => {
            let operand = eval_num(ctx, state, roll, source_id, value)?;
            let current = state
                .get(variable)
                .and_then(|v| v.as_num())
                .ok_or_else(|| {
                    validation(
                        source_id,
                        format!("state variable {variable} has no numeric value"),
                    )
                })?;
            let next = match effect {
                Effect::Add { .. } => current + operand,
                Effect::Subtract { .. } => current - operand,
                Effect::Multiply { .. } => current * operand,
                _ => operand,
            };
            if !next.is_finite() {
                return Err(validation(
                    source_id,
                    format!("state variable {variable} result is not finite"),
                ));
            }
            state.insert(variable.clone(), Value::Num(next));
            Ok(())
        }
        Effect::GrantItem { item, quantity } => {
            let qty = resolve_grant_quantity(run, source_id, state, roll, quantity)?;
            *run.inventory.entry(item.clone()).or_insert(0.0) += qty;
            grants.push((item.clone(), qty));
            Ok(())
        }
        Effect::ConsumeItem { item, quantity } => {
            let qty = resolve_grant_quantity(run, source_id, state, roll, quantity)?;
            consume_from_inventory(run, source_id, item, qty)
        }
        Effect::SellItem {
            item,
            quantity,
            variable,
            value,
        } => {
            let qty = resolve_grant_quantity(run, source_id, state, roll, quantity)?;
            let unit = eval_num(ctx, state, roll, source_id, value)?;
            if !unit.is_finite() {
                return Err(validation(
                    source_id,
                    format!("sell value {unit} is not finite"),
                ));
            }
            consume_from_inventory(run, source_id, item, qty)?;
            let current = state
                .get(variable)
                .and_then(|v| v.as_num())
                .ok_or_else(|| {
                    validation(
                        source_id,
                        format!("state variable {variable} has no numeric value"),
                    )
                })?;
            let next = current + qty * unit;
            if !next.is_finite() {
                return Err(validation(
                    source_id,
                    format!("state variable {variable} result is not finite"),
                ));
            }
            state.insert(variable.clone(), Value::Num(next));
            Ok(())
        }
        Effect::SellAllItems { variable, prices } => {
            let mut total = 0.0f64;
            for price in prices {
                let unit = eval_num(ctx, state, roll, source_id, &price.value)?;
                if !unit.is_finite() {
                    return Err(validation(
                        source_id,
                        format!("sell price for {} is not finite", price.item),
                    ));
                }
                let qty = run.inventory.get(&price.item).copied().unwrap_or(0.0);
                total += qty * unit;
                if !total.is_finite() {
                    return Err(validation(
                        source_id,
                        "sell-all total is not finite".to_string(),
                    ));
                }
            }
            let current = state
                .get(variable)
                .and_then(|v| v.as_num())
                .ok_or_else(|| {
                    validation(
                        source_id,
                        format!("state variable {variable} has no numeric value"),
                    )
                })?;
            let next = current + total;
            if !next.is_finite() {
                return Err(validation(
                    source_id,
                    format!("state variable {variable} result is not finite"),
                ));
            }
            for price in prices {
                run.inventory.remove(&price.item);
            }
            state.insert(variable.clone(), Value::Num(next));
            Ok(())
        }
        Effect::SetEntityProperty {
            entity,
            property,
            value,
        } => {
            let new_value = match value {
                FormulaOrValue::Literal(v) => {
                    if !v.is_finite() {
                        return Err(validation(
                            source_id,
                            format!("literal value {v} is not finite"),
                        ));
                    }
                    Value::Num(*v)
                }
                FormulaOrValue::Formula(text) => ctx
                    .eval_dynamic(text, state, roll)
                    .map_err(|e| validation(source_id, e.to_string()))?,
            };
            let mut runtime = run.entities.borrow_mut();
            let def_id = runtime
                .instances
                .iter()
                .find(|(_, list)| list.iter().any(|(id, _)| id == entity))
                .map(|(def_id, _)| def_id.clone());
            let Some(def_id) = def_id else {
                return Err(validation(
                    source_id,
                    format!("unknown entity instance {entity}"),
                ));
            };
            let expected_kind = runtime.defs.get(&def_id).and_then(|properties| {
                properties
                    .iter()
                    .find(|(id, _, _, _)| id == property)
                    .map(|(_, kind, _, _)| *kind)
            });
            if expected_kind == Some(crate::variables::VarKind::Reference)
                && let Value::Choice(target_id) = &new_value
                && !target_id.is_empty()
                && !runtime.contains(target_id)
            {
                return Err(validation(
                    source_id,
                    format!(
                        "entity {entity} property {property} references unknown instance {target_id}"
                    ),
                ));
            }
            let Some((_, values)) = runtime.find_mut(entity) else {
                return Err(validation(
                    source_id,
                    format!("unknown entity instance {entity}"),
                ));
            };
            if !values.contains_key(property) {
                return Err(validation(
                    source_id,
                    format!("entity {entity} has no property {property}"),
                ));
            }
            if let Some(kind) = expected_kind
                && !kind.matches(&new_value)
            {
                return Err(validation(
                    source_id,
                    format!(
                        "entity {entity} property {property} expects {} but got {}",
                        kind.type_name(),
                        new_value.type_name()
                    ),
                ));
            }
            values.insert(property.clone(), new_value);
            Ok(())
        }
        Effect::AddEntityProperty {
            entity,
            property,
            value,
        } => {
            let operand = eval_num(ctx, state, roll, source_id, value)?;
            let mut runtime = run.entities.borrow_mut();
            let Some((_, values)) = runtime.find_mut(entity) else {
                return Err(validation(
                    source_id,
                    format!("unknown entity instance {entity}"),
                ));
            };
            let current = values
                .get(property)
                .and_then(|v| v.as_num())
                .ok_or_else(|| {
                    validation(
                        source_id,
                        format!("entity {entity} property {property} has no numeric value"),
                    )
                })?;
            let next = current + operand;
            if !next.is_finite() {
                return Err(validation(
                    source_id,
                    format!("entity {entity} property {property} result is not finite"),
                ));
            }
            values.insert(property.clone(), Value::Num(next));
            Ok(())
        }
        Effect::CreateEntity {
            entity,
            def_id,
            values: field_values,
        } => {
            let mut evaluated: HashMap<String, Value> = HashMap::new();
            for (key, field) in field_values {
                let value = match field {
                    FormulaOrValue::Literal(v) => {
                        if !v.is_finite() {
                            return Err(validation(
                                source_id,
                                format!("literal value {v} is not finite"),
                            ));
                        }
                        Value::Num(*v)
                    }
                    FormulaOrValue::Formula(text) => ctx
                        .eval_dynamic(text, state, roll)
                        .map_err(|e| validation(source_id, e.to_string()))?,
                };
                evaluated.insert(key.clone(), value);
            }
            run.entities
                .borrow_mut()
                .create(entity, def_id, evaluated)
                .map_err(|e| validation(source_id, e.to_string()))
        }
        Effect::DeleteEntity { entity } => {
            let mut runtime = run.entities.borrow_mut();
            if !runtime.contains(entity) {
                return Err(validation(
                    source_id,
                    format!("unknown entity instance {entity}"),
                ));
            }
            let referrers = runtime.referrers(entity);
            if let Some((def_id, referrer_id, property)) = referrers.first() {
                return Err(validation(
                    source_id,
                    format!(
                        "cannot delete {entity}: still referenced by {referrer_id}.{property} (def {def_id})"
                    ),
                ));
            }
            runtime.delete(entity);
            Ok(())
        }
        Effect::Transfer { from, to, amount } => {
            let qty = eval_num(ctx, state, roll, source_id, amount)?;
            if !qty.is_finite() || qty < 0.0 {
                return Err(validation(
                    source_id,
                    format!("transfer amount {qty} must be finite and >= 0"),
                ));
            }
            if from == to {
                return Ok(());
            }
            let from_value = state.get(from).and_then(|v| v.as_num()).ok_or_else(|| {
                validation(
                    source_id,
                    format!("state variable {from} has no numeric value"),
                )
            })?;
            let to_value = state.get(to).and_then(|v| v.as_num()).ok_or_else(|| {
                validation(
                    source_id,
                    format!("state variable {to} has no numeric value"),
                )
            })?;
            if qty > from_value {
                return Err(validation(
                    source_id,
                    format!("insufficient {from}: have {from_value}, need {qty}"),
                ));
            }
            let next_from = from_value - qty;
            let next_to = to_value + qty;
            if !next_from.is_finite() || !next_to.is_finite() {
                return Err(validation(
                    source_id,
                    "transfer result is not finite".to_string(),
                ));
            }
            state.insert(from.clone(), Value::Num(next_from));
            state.insert(to.clone(), Value::Num(next_to));
            Ok(())
        }
        Effect::CancelEvent { id } => match &run.scheduler {
            Some(scheduler) => {
                scheduler.borrow_mut().cancel(id);
                Ok(())
            }
            None => Err(validation(
                source_id,
                "cancel_event used outside a scheduled scenario run".to_string(),
            )),
        },
        Effect::TriggerSource { source: target } => {
            let nested = attempt_inner(
                run.sources,
                target,
                run.ctx,
                state,
                &mut *run.rng,
                run.depth + 1,
                run.inventory,
                run.stream_counters,
                run.root_seed,
            )?;
            grants.extend(nested.grants);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::variables::{VarKind, VariableDef};

    fn ctx_with(defs: Vec<VariableDef>) -> EvalContext {
        EvalContext::new(defs, HashMap::new(), HashMap::new())
    }

    fn num_state(pairs: &[(&str, f64)]) -> HashMap<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), Value::Num(*v)))
            .collect()
    }

    fn xp_sources() -> Vec<SourceDef> {
        vec![
            SourceDef {
                id: "slime".to_string(),
                name: String::new(),
                kind: SourceKind::Chance,
                condition: None,
                probability: Some(FormulaOrValue::literal(0.25)),
                min: None,
                max: None,
                dice_count: None,
                dice_sides: None,
                dice_modifier: None,
                keep_mode: KeepMode::None,
                keep: None,
                keep_count: None,
                draws_range: None,
                target: None,
                draws: None,
                replacement: None,
                outcomes: vec![OutcomeDef {
                    id: "xp-roll".to_string(),
                    enabled: true,
                    condition: Some("success".to_string()),
                    item_id: None,
                    weight: None,
                    probability: None,
                    quantity: None,
                    effects: vec![Effect::TriggerSource {
                        source: "xp-range".to_string(),
                    }],
                }],
                mean: None,
                stddev: None,
                rate: None,
                stream: None,
            },
            SourceDef {
                id: "xp-range".to_string(),
                name: String::new(),
                kind: SourceKind::IntegerRange,
                condition: None,
                probability: None,
                min: Some(FormulaOrValue::literal(10.0)),
                max: Some(FormulaOrValue::literal(20.0)),
                dice_count: None,
                dice_sides: None,
                dice_modifier: None,
                keep_mode: KeepMode::None,
                keep: None,
                keep_count: None,
                draws_range: None,
                target: None,
                draws: None,
                replacement: None,
                outcomes: vec![OutcomeDef {
                    id: "grant-xp".to_string(),
                    enabled: true,
                    condition: None,
                    item_id: None,
                    weight: None,
                    probability: None,
                    quantity: None,
                    effects: vec![Effect::Add {
                        variable: "xp".to_string(),
                        value: FormulaOrValue::formula("roll_value"),
                    }],
                }],
                mean: None,
                stddev: None,
                rate: None,
                stream: None,
            },
        ]
    }

    #[test]
    fn named_stream_is_isolated_from_main_rng() {
        let mut streamed = SourceDef {
            id: "streamed".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::literal(0.5)),
            stream: Some("alpha".to_string()),
            ..SourceDef::default()
        };
        let mut plain = SourceDef {
            id: "plain".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::literal(0.5)),
            ..SourceDef::default()
        };
        let ctx = ctx_with(vec![]);
        let run_streamed = |interleave_plain: bool| {
            let sources = vec![streamed.clone(), plain.clone()];
            let mut state = HashMap::new();
            let mut rng = SeededRng::new(7);
            let mut inventory = std::collections::BTreeMap::new();
            let mut counters: HashMap<String, u64> = HashMap::new();
            let mut sequence = Vec::new();
            for _ in 0..50 {
                if interleave_plain {
                    attempt_source(
                        &sources,
                        "plain",
                        &ctx,
                        &mut state,
                        &mut rng,
                        &mut inventory,
                        &mut counters,
                        7,
                    )
                    .unwrap();
                }
                let outcome = attempt_source(
                    &sources,
                    "streamed",
                    &ctx,
                    &mut state,
                    &mut rng,
                    &mut inventory,
                    &mut counters,
                    7,
                )
                .unwrap();
                sequence.push(outcome.success);
            }
            sequence
        };
        let alone = run_streamed(false);
        let interleaved = run_streamed(true);
        assert_eq!(alone, interleaved);
        assert!(alone.contains(&true) && alone.contains(&false));
        streamed.outcomes.clear();
        plain.outcomes.clear();
    }

    #[test]
    fn failing_outcome_rolls_back_entity_mutations() {
        let mut source = xp_sources()[0].clone();
        source.probability = Some(FormulaOrValue::literal(1.0));
        source.outcomes = vec![OutcomeDef {
            id: "boom".to_string(),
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
                    value: FormulaOrValue::literal(50.0),
                },
                Effect::SellItem {
                    item: "gem".to_string(),
                    quantity: GrantQuantity::amount(FormulaOrValue::literal(1.0)),
                    variable: "xp".to_string(),
                    value: FormulaOrValue::literal(10.0),
                },
            ],
        }];
        let sources = vec![source];
        let runtime = crate::variables::EntityRuntime::new(
            [(
                "customer".to_string(),
                vec![(
                    "spending".to_string(),
                    VarKind::Number,
                    Value::Num(0.0),
                    None,
                )],
            )]
            .into_iter()
            .collect(),
            [(
                "customer".to_string(),
                vec![(
                    "c1".to_string(),
                    HashMap::from([("spending".to_string(), Value::Num(10.0))]),
                )],
            )]
            .into_iter()
            .collect(),
        );
        let entities = crate::variables::shared_entities(runtime);
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(0.0),
        )])
        .with_entities_shared(entities.clone());
        let mut state = num_state(&[("xp", 0.0)]);
        let mut rng = SeededRng::new(42);
        let result = attempt_source(
            &sources,
            "slime",
            &ctx,
            &mut state,
            &mut rng,
            &mut std::collections::BTreeMap::new(),
            &mut HashMap::new(),
            42,
        );
        assert!(result.is_err());
        let runtime = entities.borrow();
        let c1 = runtime.instances["customer"]
            .iter()
            .find(|(id, _)| id == "c1")
            .unwrap();
        assert_eq!(c1.1["spending"], Value::Num(10.0));
    }

    #[test]
    fn nested_trigger_failure_rolls_back_all_levels() {
        let make = |id: &str, effects: Vec<Effect>| SourceDef {
            id: id.to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::literal(1.0)),
            outcomes: vec![OutcomeDef {
                id: format!("{id}-outcome"),
                enabled: true,
                condition: Some("success".to_string()),
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects,
            }],
            ..SourceDef::default()
        };
        let sources = vec![
            make(
                "a",
                vec![
                    Effect::Add {
                        variable: "xp".to_string(),
                        value: FormulaOrValue::literal(1.0),
                    },
                    Effect::TriggerSource {
                        source: "b".to_string(),
                    },
                ],
            ),
            make(
                "b",
                vec![
                    Effect::GrantItem {
                        item: "gem".to_string(),
                        quantity: GrantQuantity::amount(FormulaOrValue::literal(3.0)),
                    },
                    Effect::TriggerSource {
                        source: "c".to_string(),
                    },
                ],
            ),
            make(
                "c",
                vec![
                    Effect::Add {
                        variable: "xp".to_string(),
                        value: FormulaOrValue::literal(100.0),
                    },
                    Effect::SellItem {
                        item: "gem".to_string(),
                        quantity: GrantQuantity::amount(FormulaOrValue::literal(99.0)),
                        variable: "xp".to_string(),
                        value: FormulaOrValue::literal(1.0),
                    },
                ],
            ),
        ];
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(7.0),
        )]);
        let mut state = num_state(&[("xp", 7.0)]);
        let mut rng = SeededRng::new(3);
        let mut inventory = std::collections::BTreeMap::new();
        let mut counters: HashMap<String, u64> = HashMap::new();
        let result = attempt_source(
            &sources,
            "a",
            &ctx,
            &mut state,
            &mut rng,
            &mut inventory,
            &mut counters,
            3,
        );
        assert!(result.is_err());
        assert_eq!(state["xp"].as_num().unwrap(), 7.0);
        assert!(inventory.is_empty());
    }

    #[test]
    fn nested_failure_rolls_back_entities_transfers_and_cancels() {
        let make = |id: &str, effects: Vec<Effect>| SourceDef {
            id: id.to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::literal(1.0)),
            outcomes: vec![OutcomeDef {
                id: format!("{id}-outcome"),
                enabled: true,
                condition: Some("success".to_string()),
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects,
            }],
            ..SourceDef::default()
        };
        let sources = vec![
            make(
                "a",
                vec![
                    Effect::CreateEntity {
                        entity: "policy-1".to_string(),
                        def_id: "machine".to_string(),
                        values: HashMap::from([("rate".to_string(), FormulaOrValue::literal(5.0))]),
                    },
                    Effect::CancelEvent {
                        id: "ev".to_string(),
                    },
                    Effect::TriggerSource {
                        source: "b".to_string(),
                    },
                ],
            ),
            make(
                "b",
                vec![
                    Effect::Transfer {
                        from: "warehouse".to_string(),
                        to: "shop".to_string(),
                        amount: FormulaOrValue::literal(3.0),
                    },
                    Effect::TriggerSource {
                        source: "c".to_string(),
                    },
                ],
            ),
            make(
                "c",
                vec![
                    Effect::AddEntityProperty {
                        entity: "policy-1".to_string(),
                        property: "rate".to_string(),
                        value: FormulaOrValue::literal(50.0),
                    },
                    Effect::SellItem {
                        item: "gem".to_string(),
                        quantity: GrantQuantity::amount(FormulaOrValue::literal(99.0)),
                        variable: "warehouse".to_string(),
                        value: FormulaOrValue::literal(1.0),
                    },
                ],
            ),
        ];
        let runtime = crate::variables::EntityRuntime::new(
            [(
                "machine".to_string(),
                vec![("rate".to_string(), VarKind::Number, Value::Num(0.0), None)],
            )]
            .into_iter()
            .collect(),
            HashMap::new(),
        );
        let entities = crate::variables::shared_entities(runtime);
        let scheduler =
            std::rc::Rc::new(std::cell::RefCell::new(crate::scheduler::Scheduler::new()));
        scheduler.borrow_mut().schedule(5.0, "ev", "a").unwrap();
        let ctx = ctx_with(vec![
            VariableDef::state("warehouse", VarKind::Number, Value::Num(10.0)),
            VariableDef::state("shop", VarKind::Number, Value::Num(0.0)),
        ])
        .with_entities_shared(entities.clone())
        .with_scheduler(scheduler.clone());
        let mut state = num_state(&[("warehouse", 10.0), ("shop", 0.0)]);
        let mut rng = SeededRng::new(3);
        let mut inventory = std::collections::BTreeMap::new();
        let mut counters: HashMap<String, u64> = HashMap::new();
        let result = attempt_source(
            &sources,
            "a",
            &ctx,
            &mut state,
            &mut rng,
            &mut inventory,
            &mut counters,
            3,
        );
        assert!(result.is_err());
        assert_eq!(state["warehouse"].as_num().unwrap(), 10.0);
        assert_eq!(state["shop"].as_num().unwrap(), 0.0);
        assert!(!entities.borrow().contains("policy-1"));
        assert!(!scheduler.borrow().is_cancelled("ev"));
        assert!(inventory.is_empty());
    }

    #[test]
    fn xp_case_mean_matches_expected() {
        let sources = xp_sources();
        validate_sources(&sources).unwrap();
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(0.0),
        )]);
        let mut state = num_state(&[("xp", 0.0)]);
        let mut rng = SeededRng::new(42);
        let trials = 20_000;
        for _ in 0..trials {
            attempt_source(
                &sources,
                "slime",
                &ctx,
                &mut state,
                &mut rng,
                &mut std::collections::BTreeMap::new(),
                &mut std::collections::HashMap::new(),
                0,
            )
            .unwrap();
        }
        let mean = state["xp"].as_num().unwrap() / trials as f64;
        assert!((3.6..=3.9).contains(&mean), "mean xp per attempt {mean}");
    }

    #[test]
    fn failing_outcome_rolls_back_its_effects() {
        let mut source = xp_sources()[0].clone();
        source.probability = Some(FormulaOrValue::literal(1.0));
        source.outcomes = vec![OutcomeDef {
            id: "boom".to_string(),
            enabled: true,
            condition: Some("success".to_string()),
            item_id: None,
            weight: None,
            probability: None,
            quantity: None,
            effects: vec![
                Effect::Add {
                    variable: "xp".to_string(),
                    value: FormulaOrValue::literal(5.0),
                },
                Effect::SellItem {
                    item: "gem".to_string(),
                    quantity: GrantQuantity::amount(FormulaOrValue::literal(1.0)),
                    variable: "xp".to_string(),
                    value: FormulaOrValue::literal(10.0),
                },
            ],
        }];
        let sources = vec![source];
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(7.0),
        )]);
        let mut state = num_state(&[("xp", 7.0)]);
        let mut rng = SeededRng::new(42);
        let mut inventory = std::collections::BTreeMap::new();
        let result = attempt_source(
            &sources,
            "slime",
            &ctx,
            &mut state,
            &mut rng,
            &mut inventory,
            &mut std::collections::HashMap::new(),
            42,
        );
        assert!(result.is_err());
        assert_eq!(state["xp"].as_num().unwrap(), 7.0);
        assert!(inventory.is_empty());
    }

    #[test]
    fn d20_case_success_rate_matches_exact() {
        let sources = vec![SourceDef {
            id: "check".to_string(),
            name: String::new(),
            kind: SourceKind::Dice,
            condition: None,
            probability: None,
            min: None,
            max: None,
            dice_count: Some(FormulaOrValue::literal(1.0)),
            dice_sides: Some(FormulaOrValue::literal(20.0)),
            dice_modifier: Some(FormulaOrValue::formula("level")),
            keep_mode: KeepMode::None,
            keep: None,
            keep_count: None,
            draws_range: None,
            target: Some(FormulaOrValue::literal(15.0)),
            draws: None,
            replacement: None,
            outcomes: vec![
                OutcomeDef {
                    id: "success".to_string(),
                    enabled: true,
                    condition: Some("success".to_string()),
                    item_id: None,
                    weight: None,
                    probability: None,
                    quantity: None,
                    effects: vec![Effect::Add {
                        variable: "wins".to_string(),
                        value: FormulaOrValue::literal(1.0),
                    }],
                },
                OutcomeDef {
                    id: "crit-success".to_string(),
                    enabled: true,
                    condition: Some("critical_success".to_string()),
                    item_id: None,
                    weight: None,
                    probability: None,
                    quantity: None,
                    effects: vec![Effect::Add {
                        variable: "crits".to_string(),
                        value: FormulaOrValue::literal(1.0),
                    }],
                },
            ],
            mean: None,
            stddev: None,
            rate: None,
            stream: None,
        }];
        let ctx = ctx_with(vec![
            VariableDef::input("level", VarKind::Number, Value::Num(3.0)),
            VariableDef::state("wins", VarKind::Number, Value::Num(0.0)),
            VariableDef::state("crits", VarKind::Number, Value::Num(0.0)),
        ]);
        let mut state = num_state(&[("wins", 0.0), ("crits", 0.0)]);
        let mut rng = SeededRng::new(7);
        let trials = 20_000;
        for _ in 0..trials {
            attempt_source(
                &sources,
                "check",
                &ctx,
                &mut state,
                &mut rng,
                &mut std::collections::BTreeMap::new(),
                &mut std::collections::HashMap::new(),
                0,
            )
            .unwrap();
        }
        let rate = state["wins"].as_num().unwrap() / trials as f64;
        assert!((0.42..=0.48).contains(&rate), "success rate {rate}");
        assert!(state["crits"].as_num().unwrap() > 0.0);
    }

    #[test]
    fn pity_guarantees_drop_by_attempt_20() {
        let sources = vec![SourceDef {
            id: "gem-drop".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            condition: None,
            probability: Some(FormulaOrValue::formula("pity_chance")),
            min: None,
            max: None,
            dice_count: None,
            dice_sides: None,
            dice_modifier: None,
            keep_mode: KeepMode::None,
            keep: None,
            keep_count: None,
            draws_range: None,
            target: None,
            draws: None,
            replacement: None,
            outcomes: vec![OutcomeDef {
                id: "grant-gem".to_string(),
                enabled: true,
                condition: Some("success".to_string()),
                item_id: None,
                weight: None,
                probability: None,
                quantity: None,
                effects: vec![Effect::GrantItem {
                    item: "gem".to_string(),
                    quantity: GrantQuantity::amount(FormulaOrValue::literal(1.0)),
                }],
            }],
            mean: None,
            stddev: None,
            rate: None,
            stream: None,
        }];
        let ctx = ctx_with(vec![
            VariableDef::state("counter_since_drop", VarKind::Number, Value::Num(0.0)),
            VariableDef::derived(
                "pity_chance",
                VarKind::Number,
                "min(0.05 + 0.05 * counter_since_drop, 1)",
            ),
        ]);
        for seed in [1u64, 2, 3, 99, 12345] {
            let mut state = num_state(&[("counter_since_drop", 0.0)]);
            let mut rng = SeededRng::new(seed);
            let mut dropped_at = None;
            for attempt in 1..=20 {
                let outcome = attempt_source(
                    &sources,
                    "gem-drop",
                    &ctx,
                    &mut state,
                    &mut rng,
                    &mut std::collections::BTreeMap::new(),
                    &mut std::collections::HashMap::new(),
                    0,
                )
                .unwrap();
                if outcome.success {
                    dropped_at = Some(attempt);
                    break;
                }
                let counter = state["counter_since_drop"].as_num().unwrap() + 1.0;
                state.insert("counter_since_drop".to_string(), Value::Num(counter));
            }
            assert!(
                dropped_at.is_some(),
                "seed {seed} no drop within 20 attempts"
            );
        }
    }

    #[test]
    fn source_condition_skips_without_consuming_success() {
        let mut sources = xp_sources();
        sources[0].condition = Some("false".to_string());
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(0.0),
        )]);
        let mut state = num_state(&[("xp", 0.0)]);
        let mut rng = SeededRng::new(1);
        let outcome = attempt_source(
            &sources,
            "slime",
            &ctx,
            &mut state,
            &mut rng,
            &mut std::collections::BTreeMap::new(),
            &mut std::collections::HashMap::new(),
            0,
        )
        .unwrap();
        assert!(outcome.skipped);
        assert!(!outcome.success);
        assert_eq!(state["xp"].as_num().unwrap(), 0.0);
    }

    #[test]
    fn trigger_cycle_rejected_by_validation() {
        let mut sources = xp_sources();
        sources[1].outcomes[0].effects = vec![Effect::TriggerSource {
            source: "slime".to_string(),
        }];
        assert!(validate_sources(&sources).is_err());
    }

    #[test]
    fn disabled_outcome_does_not_fire() {
        let mut sources = xp_sources();
        sources[0].probability = Some(FormulaOrValue::literal(1.0));
        sources[1].outcomes[0].enabled = false;
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(0.0),
        )]);
        let mut state = num_state(&[("xp", 0.0)]);
        let mut rng = SeededRng::new(1);
        let outcome = attempt_source(
            &sources,
            "slime",
            &ctx,
            &mut state,
            &mut rng,
            &mut std::collections::BTreeMap::new(),
            &mut std::collections::HashMap::new(),
            0,
        )
        .unwrap();
        assert!(outcome.success);
        assert_eq!(state["xp"].as_num().unwrap(), 0.0);
    }

    #[test]
    fn weighted_table_source_runs_and_fires_selected_effects_only() {
        fn table_outcome(
            id: &str,
            item: &str,
            weight: f64,
            quantity: (u32, u32),
            effects: Vec<Effect>,
        ) -> OutcomeDef {
            OutcomeDef {
                id: id.to_string(),
                enabled: true,
                item_id: Some(item.to_string()),
                weight: Some(FormulaOrValue::literal(weight)),
                quantity: Some(GrantQuantity::Range {
                    min: FormulaOrValue::literal(f64::from(quantity.0)),
                    max: FormulaOrValue::literal(f64::from(quantity.1)),
                }),
                effects,
                ..OutcomeDef::default()
            }
        }
        let sources = vec![SourceDef {
            id: "boss-table".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![
                table_outcome(
                    "sword-drop",
                    "sword",
                    1.0,
                    (1, 1),
                    vec![Effect::Add {
                        variable: "swords_seen".to_string(),
                        value: FormulaOrValue::literal(1.0),
                    }],
                ),
                table_outcome("shield-drop", "shield", 2.0, (1, 1), vec![]),
                table_outcome("potion-drop", "potion", 9.0, (1, 2), vec![]),
                table_outcome("gold-drop", "gold-coin", 88.0, (10, 20), vec![]),
            ],
            ..SourceDef::default()
        }];
        let ctx = ctx_with(vec![VariableDef::state(
            "swords_seen",
            VarKind::Number,
            Value::Num(0.0),
        )]);
        let mut state = num_state(&[("swords_seen", 0.0)]);
        let mut rng = SeededRng::new(99);
        let trials = 20_000;
        let mut sword_grants = 0f64;
        for _ in 0..trials {
            let outcome = attempt_source(
                &sources,
                "boss-table",
                &ctx,
                &mut state,
                &mut rng,
                &mut std::collections::BTreeMap::new(),
                &mut std::collections::HashMap::new(),
                0,
            )
            .unwrap();
            assert!(outcome.success);
            for (item, qty) in &outcome.grants {
                if item == "sword" {
                    sword_grants += qty;
                }
            }
        }
        let rate = sword_grants / trials as f64;
        assert!((0.007..=0.014).contains(&rate), "sword rate {rate}");
        assert_eq!(state["swords_seen"].as_num().unwrap(), sword_grants);
    }

    #[test]
    fn exact_probabilities_for_chance_range_and_dice() {
        let defs = vec![
            VariableDef::input("level", VarKind::Number, Value::Num(3.0)),
            VariableDef::derived(
                "pity_chance",
                VarKind::Number,
                "min(0.05 + 0.05 * counter_since_drop, 1)",
            ),
            VariableDef::state("counter_since_drop", VarKind::Number, Value::Num(0.0)),
        ];
        let ctx = ctx_with(defs.clone());

        let mut sources = xp_sources();
        assert_eq!(
            exact_source_success_probability(&sources, "slime", &defs, &ctx).unwrap(),
            0.25
        );
        assert_eq!(
            exact_source_success_probability(&sources, "xp-range", &defs, &ctx).unwrap(),
            1.0
        );

        sources[0].probability = Some(FormulaOrValue::formula("pity_chance"));
        assert!(matches!(
            exact_source_success_probability(&sources, "slime", &defs, &ctx),
            Err(CoreError::Unsupported(_))
        ));

        let dice = SourceDef {
            id: "check".to_string(),
            name: String::new(),
            kind: SourceKind::Dice,
            dice_count: Some(FormulaOrValue::literal(1.0)),
            dice_sides: Some(FormulaOrValue::literal(20.0)),
            dice_modifier: Some(FormulaOrValue::formula("level")),
            target: Some(FormulaOrValue::literal(15.0)),
            ..SourceDef::default()
        };
        let p = exact_source_success_probability(&[dice], "check", &defs, &ctx).unwrap();
        assert!((p - 0.45).abs() < 1e-12, "p {p}");
    }

    #[test]
    fn validate_sources_checks_required_fields() {
        let mut missing_p = SourceDef {
            id: "c".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            ..SourceDef::default()
        };
        assert!(validate_sources(&[missing_p.clone()]).is_err());
        let err = validate_sources(&[missing_p.clone()])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("project.sources[0]:"),
            "error names the field path: {err}"
        );
        missing_p.probability = Some(FormulaOrValue::literal(0.5));
        validate_sources(&[missing_p]).unwrap();

        let bad_range = SourceDef {
            id: "r".to_string(),
            name: String::new(),
            kind: SourceKind::IntegerRange,
            min: Some(FormulaOrValue::literal(20.0)),
            max: Some(FormulaOrValue::literal(10.0)),
            ..SourceDef::default()
        };
        assert!(validate_sources(&[bad_range]).is_err());

        let dice_no_target = SourceDef {
            id: "d".to_string(),
            name: String::new(),
            kind: SourceKind::Dice,
            dice_count: Some(FormulaOrValue::literal(1.0)),
            dice_sides: Some(FormulaOrValue::literal(20.0)),
            outcomes: vec![OutcomeDef {
                id: "s".to_string(),
                enabled: true,
                condition: Some("success".to_string()),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert!(validate_sources(&[dice_no_target]).is_err());

        let table_no_item = SourceDef {
            id: "t".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert!(validate_sources(&[table_no_item]).is_err());
    }

    #[test]
    fn exact_probabilities_for_independent_and_multiple() {
        let defs: Vec<VariableDef> = vec![];
        let ctx = ctx_with(defs.clone());

        let independent = SourceDef {
            id: "ambush".to_string(),
            name: String::new(),
            kind: SourceKind::IndependentRolls,
            outcomes: vec![
                OutcomeDef {
                    id: "a".to_string(),
                    enabled: true,
                    item_id: Some("stim".to_string()),
                    probability: Some(FormulaOrValue::literal(0.5)),
                    ..OutcomeDef::default()
                },
                OutcomeDef {
                    id: "b".to_string(),
                    enabled: true,
                    item_id: Some("ammo".to_string()),
                    probability: Some(FormulaOrValue::literal(0.5)),
                    ..OutcomeDef::default()
                },
            ],
            ..SourceDef::default()
        };
        assert_eq!(
            exact_source_success_probability(&[independent], "ambush", &defs, &ctx).unwrap(),
            0.75
        );

        let mut multiple = SourceDef {
            id: "multi".to_string(),
            name: String::new(),
            kind: SourceKind::MultipleWeighted,
            draws: Some(FormulaOrValue::literal(2.0)),
            replacement: Some(true),
            outcomes: vec![OutcomeDef {
                id: "a".to_string(),
                enabled: true,
                item_id: Some("ammo".to_string()),
                weight: Some(FormulaOrValue::literal(1.0)),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert_eq!(
            exact_source_success_probability(std::slice::from_ref(&multiple), "multi", &defs, &ctx)
                .unwrap(),
            1.0
        );
        multiple.draws = Some(FormulaOrValue::literal(0.0));
        assert_eq!(
            exact_source_success_probability(std::slice::from_ref(&multiple), "multi", &defs, &ctx)
                .unwrap(),
            0.0
        );
    }

    #[test]
    fn exact_table_item_probability_matches_loot_case() {
        fn table_outcome(id: &str, item: &str, weight: f64) -> OutcomeDef {
            OutcomeDef {
                id: id.to_string(),
                enabled: true,
                item_id: Some(item.to_string()),
                weight: Some(FormulaOrValue::literal(weight)),
                ..OutcomeDef::default()
            }
        }
        let sources = vec![SourceDef {
            id: "boss-table".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![
                table_outcome("sword-drop", "sword", 1.0),
                table_outcome("shield-drop", "shield", 2.0),
                table_outcome("potion-drop", "potion", 9.0),
                table_outcome("gold-drop", "gold-coin", 88.0),
            ],
            ..SourceDef::default()
        }];
        let defs: Vec<VariableDef> = vec![];
        let ctx = ctx_with(defs.clone());
        let p = exact_table_item_probability(&sources, "boss-table", "sword", &defs, &ctx).unwrap();
        assert!((p - 0.01).abs() < 1e-12, "p {p}");
        assert!(exact_table_item_probability(&sources, "boss-table", "nope", &defs, &ctx).is_err());
        let expected_sword =
            exact_table_expected_quantity(&sources, "boss-table", "sword", &defs, &ctx).unwrap();
        assert!(
            (expected_sword - 0.01).abs() < 1e-12,
            "expected {expected_sword}"
        );
        let expected_gold =
            exact_table_expected_quantity(&sources, "boss-table", "gold-coin", &defs, &ctx)
                .unwrap();
        assert!(
            (expected_gold - 0.88).abs() < 1e-12,
            "expected {expected_gold}"
        );
    }

    #[test]
    fn exact_expected_roll_values_match_cases() {
        let defs: Vec<VariableDef> = vec![VariableDef::input(
            "level",
            VarKind::Number,
            Value::Num(3.0),
        )];
        let ctx = ctx_with(defs.clone());
        let sources = xp_sources();
        assert_eq!(
            exact_expected_roll_value(&sources, "slime", &defs, &ctx).unwrap(),
            0.25
        );
        assert_eq!(
            exact_expected_roll_value(&sources, "xp-range", &defs, &ctx).unwrap(),
            15.0
        );

        let dice = SourceDef {
            id: "check".to_string(),
            name: String::new(),
            kind: SourceKind::Dice,
            dice_count: Some(FormulaOrValue::literal(2.0)),
            dice_sides: Some(FormulaOrValue::literal(6.0)),
            ..SourceDef::default()
        };
        assert_eq!(
            exact_expected_roll_value(&[dice], "check", &defs, &ctx).unwrap(),
            7.0
        );
    }

    #[test]
    fn validate_sources_checks_literal_dice_bounds() {
        let base = SourceDef {
            id: "d".to_string(),
            name: String::new(),
            kind: SourceKind::Dice,
            dice_count: Some(FormulaOrValue::literal(1.0)),
            dice_sides: Some(FormulaOrValue::literal(20.0)),
            ..SourceDef::default()
        };
        validate_sources(std::slice::from_ref(&base)).unwrap();

        let mut bad_count = base.clone();
        bad_count.dice_count = Some(FormulaOrValue::literal(0.0));
        assert!(validate_sources(&[bad_count]).is_err());

        let mut bad_sides = base;
        bad_sides.dice_sides = Some(FormulaOrValue::literal(1.0));
        assert!(validate_sources(&[bad_sides]).is_err());
    }

    #[test]
    fn validate_sources_checks_literal_probability_bounds() {
        let bad = SourceDef {
            id: "c".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::literal(1.5)),
            ..SourceDef::default()
        };
        assert!(validate_sources(&[bad]).is_err());

        let bad_outcome = SourceDef {
            id: "t".to_string(),
            name: String::new(),
            kind: SourceKind::IndependentRolls,
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                item_id: Some("ammo".to_string()),
                probability: Some(FormulaOrValue::literal(-0.5)),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert!(validate_sources(&[bad_outcome]).is_err());
    }

    #[test]
    fn table_outcome_effect_can_trigger_nested_source() {
        let mut sources = xp_sources();
        sources[0].kind = SourceKind::WeightedSingle;
        sources[0].probability = None;
        sources[0].outcomes = vec![OutcomeDef {
            id: "drop".to_string(),
            enabled: true,
            condition: None,
            item_id: Some("gem".to_string()),
            weight: Some(FormulaOrValue::literal(1.0)),
            probability: None,
            quantity: Some(GrantQuantity::Range {
                min: FormulaOrValue::literal(1.0),
                max: FormulaOrValue::literal(1.0),
            }),
            effects: vec![Effect::TriggerSource {
                source: "xp-range".to_string(),
            }],
        }];
        validate_sources(&sources).unwrap();
        let ctx = ctx_with(vec![VariableDef::state(
            "xp",
            VarKind::Number,
            Value::Num(0.0),
        )]);
        let mut state = num_state(&[("xp", 0.0)]);
        let mut rng = SeededRng::new(4);
        let outcome = attempt_source(
            &sources,
            "slime",
            &ctx,
            &mut state,
            &mut rng,
            &mut std::collections::BTreeMap::new(),
            &mut std::collections::HashMap::new(),
            0,
        )
        .unwrap();
        assert!(outcome.success);
        assert_eq!(outcome.grants, vec![("gem".to_string(), 1.0)]);
        let xp = state["xp"].as_num().unwrap();
        assert!((10.0..=20.0).contains(&xp), "xp {xp}");
    }

    #[test]
    fn exact_expected_attempts_for_chance() {
        let defs: Vec<VariableDef> = vec![];
        let ctx = ctx_with(defs.clone());
        let sources = xp_sources();
        assert_eq!(
            exact_expected_attempts_chance(&sources, "slime", &defs, &ctx).unwrap(),
            4.0
        );
        assert!(matches!(
            exact_expected_attempts_chance(&sources, "xp-range", &defs, &ctx),
            Err(CoreError::Unsupported(_))
        ));

        let mut zero = xp_sources();
        zero[0].probability = Some(FormulaOrValue::literal(0.0));
        assert!(matches!(
            exact_expected_attempts_chance(&zero, "slime", &defs, &ctx),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn validate_sources_checks_roll_references_per_kind() {
        let mut chance = SourceDef {
            id: "c".to_string(),
            name: String::new(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::literal(0.5)),
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                condition: Some("roll_value > 0".to_string()),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert!(validate_sources(&[chance.clone()]).is_err());
        chance.outcomes[0].condition = Some("success".to_string());
        validate_sources(&[chance]).unwrap();

        let mut table = SourceDef {
            id: "t".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                item_id: Some("ammo".to_string()),
                weight: Some(FormulaOrValue::literal(1.0)),
                effects: vec![Effect::Add {
                    variable: "xp".to_string(),
                    value: FormulaOrValue::formula("roll_value"),
                }],
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert!(validate_sources(std::slice::from_ref(&table)).is_err());
        table.outcomes[0].effects.clear();
        validate_sources(&[table]).unwrap();

        let mut gated = SourceDef {
            id: "g".to_string(),
            name: String::new(),
            kind: SourceKind::IntegerRange,
            condition: Some("roll_value > 3".to_string()),
            min: Some(FormulaOrValue::literal(1.0)),
            max: Some(FormulaOrValue::literal(6.0)),
            ..SourceDef::default()
        };
        assert!(validate_sources(&[gated.clone()]).is_err());
        gated.condition = None;
        validate_sources(&[gated]).unwrap();
    }

    #[test]
    fn exact_table_queries_respect_condition_and_effects() {
        let defs: Vec<VariableDef> = vec![];
        let ctx = ctx_with(defs.clone());
        let mut table = SourceDef {
            id: "t".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            condition: Some("false".to_string()),
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                item_id: Some("ammo".to_string()),
                weight: Some(FormulaOrValue::literal(1.0)),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert_eq!(
            exact_table_item_probability(&[table.clone()], "t", "ammo", &defs, &ctx).unwrap(),
            0.0
        );
        table.condition = None;
        table.outcomes[0].effects = vec![Effect::GrantItem {
            item: "extra".to_string(),
            quantity: GrantQuantity::amount(FormulaOrValue::literal(1.0)),
        }];
        assert!(matches!(
            exact_table_item_probability(&[table], "t", "ammo", &defs, &ctx),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn table_outcome_condition_gates_implicit_grant() {
        let sources = vec![SourceDef {
            id: "t".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                condition: Some("false".to_string()),
                item_id: Some("ammo".to_string()),
                weight: Some(FormulaOrValue::literal(1.0)),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        }];
        let ctx = ctx_with(vec![]);
        let mut state = HashMap::new();
        let mut rng = SeededRng::new(1);
        let outcome = attempt_source(
            &sources,
            "t",
            &ctx,
            &mut state,
            &mut rng,
            &mut std::collections::BTreeMap::new(),
            &mut std::collections::HashMap::new(),
            0,
        )
        .unwrap();
        assert!(outcome.grants.is_empty());
        assert!(!outcome.success);
    }

    #[test]
    fn validate_sources_rejects_roll_refs_in_parameters() {
        let bad = SourceDef {
            id: "c".to_string(),
            kind: SourceKind::Chance,
            probability: Some(FormulaOrValue::formula("roll_value")),
            ..SourceDef::default()
        };
        assert!(validate_sources(&[bad]).is_err());

        let bad_weight = SourceDef {
            id: "t".to_string(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                item_id: Some("ammo".to_string()),
                weight: Some(FormulaOrValue::formula("success")),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        };
        assert!(validate_sources(&[bad_weight]).is_err());
    }

    #[test]
    fn table_outcome_quantity_accepts_formulas() {
        let sources = vec![SourceDef {
            id: "t".to_string(),
            name: String::new(),
            kind: SourceKind::WeightedSingle,
            outcomes: vec![OutcomeDef {
                id: "o".to_string(),
                enabled: true,
                item_id: Some("ammo".to_string()),
                weight: Some(FormulaOrValue::literal(1.0)),
                quantity: Some(GrantQuantity::Range {
                    min: FormulaOrValue::formula("1 + level"),
                    max: FormulaOrValue::formula("1 + level"),
                }),
                ..OutcomeDef::default()
            }],
            ..SourceDef::default()
        }];
        let defs = vec![VariableDef::input(
            "level",
            VarKind::Number,
            Value::Num(2.0),
        )];
        let ctx = ctx_with(defs.clone());
        let mut state = HashMap::new();
        let mut rng = SeededRng::new(1);
        let outcome = attempt_source(
            &sources,
            "t",
            &ctx,
            &mut state,
            &mut rng,
            &mut std::collections::BTreeMap::new(),
            &mut std::collections::HashMap::new(),
            0,
        )
        .unwrap();
        assert_eq!(outcome.grants, vec![("ammo".to_string(), 3.0)]);
        assert_eq!(
            exact_table_expected_quantity(&sources, "t", "ammo", &defs, &ctx).unwrap(),
            3.0
        );
    }

    #[test]
    fn invalid_chance_probability_rejected() {
        let mut sources = xp_sources();
        sources[0].probability = Some(FormulaOrValue::literal(1.5));
        let ctx = ctx_with(vec![]);
        let mut state = HashMap::new();
        let mut rng = SeededRng::new(1);
        assert!(
            attempt_source(
                &sources,
                "slime",
                &ctx,
                &mut state,
                &mut rng,
                &mut std::collections::BTreeMap::new(),
                &mut std::collections::HashMap::new(),
                0
            )
            .is_err()
        );
    }
}
