use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::formula::{Curve, FormulaError, FormulaResult, Value, eval_formula};
use crate::sources::Effect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarRole {
    Input,
    Derived,
    State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarKind {
    Number,
    #[serde(rename = "boolean")]
    Bool,
    Choice,
    Reference,
}

impl VarKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            VarKind::Number => "number",
            VarKind::Bool => "boolean",
            VarKind::Choice => "choice",
            VarKind::Reference => "reference",
        }
    }

    pub fn matches(&self, value: &Value) -> bool {
        matches!(
            (self, value),
            (VarKind::Number, Value::Num(_))
                | (VarKind::Bool, Value::Bool(_))
                | (VarKind::Choice, Value::Choice(_))
                | (VarKind::Reference, Value::Choice(_))
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateTrigger {
    Attempt,
    Success,
    Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggregateOp {
    Sum,
    Avg,
    Min,
    Max,
    Count,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AggregateSpec {
    pub entity: String,
    #[serde(default)]
    pub property: String,
    pub op: AggregateOp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_property: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateUpdate {
    pub on: UpdateTrigger,
    pub effect: Effect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariableDef {
    pub id: String,
    pub role: VarRole,
    pub kind: VarKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub updates: Vec<StateUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_when: Option<String>,
    #[serde(default)]
    pub reset_run_start: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<FormulaOrValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<AggregateSpec>,
}

impl VariableDef {
    pub fn input(id: &str, kind: VarKind, default: Value) -> Self {
        VariableDef {
            id: id.to_string(),
            role: VarRole::Input,
            kind,
            default: Some(default),
            formula: None,
            options: Vec::new(),
            updates: Vec::new(),
            reset_when: None,
            reset_run_start: false,
            name: id.to_string(),
            label: id.to_string(),
            min: None,
            max: None,
            unit: None,
            aggregate: None,
        }
    }

    pub fn derived(id: &str, kind: VarKind, formula: &str) -> Self {
        VariableDef {
            id: id.to_string(),
            role: VarRole::Derived,
            kind,
            default: None,
            formula: Some(formula.to_string()),
            options: Vec::new(),
            updates: Vec::new(),
            reset_when: None,
            reset_run_start: false,
            name: id.to_string(),
            label: id.to_string(),
            min: None,
            max: None,
            unit: None,
            aggregate: None,
        }
    }

    pub fn state(id: &str, kind: VarKind, initial: Value) -> Self {
        VariableDef {
            id: id.to_string(),
            role: VarRole::State,
            kind,
            default: Some(initial),
            formula: None,
            options: Vec::new(),
            updates: Vec::new(),
            reset_when: None,
            reset_run_start: false,
            name: id.to_string(),
            label: id.to_string(),
            min: None,
            max: None,
            unit: None,
            aggregate: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FormulaOrValue {
    Literal(f64),
    Formula(String),
}

impl FormulaOrValue {
    pub fn literal(value: f64) -> Self {
        FormulaOrValue::Literal(value)
    }

    pub fn formula(text: &str) -> Self {
        FormulaOrValue::Formula(text.to_string())
    }

    pub fn is_formula(&self) -> bool {
        matches!(self, FormulaOrValue::Formula(_))
    }

    pub fn resolve(&self, ctx: &EvalContext) -> FormulaResult<Value> {
        match self {
            FormulaOrValue::Literal(v) => {
                if v.is_finite() {
                    Ok(Value::Num(*v))
                } else {
                    Err(FormulaError::Overflow(
                        "numeric literal is not finite".to_string(),
                    ))
                }
            }
            FormulaOrValue::Formula(text) => ctx.eval(text),
        }
    }

    pub fn resolve_number(&self, ctx: &EvalContext) -> FormulaResult<f64> {
        let value = self.resolve(ctx)?;
        value.as_num().ok_or_else(|| FormulaError::TypeMismatch {
            expected: "number".to_string(),
            found: value.type_name().to_string(),
        })
    }
}

pub const RESERVED_NAMES: &[&str] = &[
    "true",
    "false",
    "and",
    "or",
    "not",
    "if",
    "min",
    "max",
    "clamp",
    "floor",
    "ceil",
    "round",
    "abs",
    "sqrt",
    "pow",
    "log",
    "exp",
    "log10",
    "prop",
    "exists",
    "convert",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "roll_value",
    "roll_kept",
    "success",
    "critical_success",
    "critical_failure",
    "selected_outcome",
];

pub fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    !RESERVED_NAMES.contains(&name)
}

pub type EntityPropertyRuntime = Vec<(String, VarKind, Value, Option<String>)>;
pub type EntityInstanceValues = HashMap<String, Value>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntityRuntime {
    pub defs: HashMap<String, EntityPropertyRuntime>,
    pub instances: HashMap<String, Vec<(String, EntityInstanceValues)>>,
}

impl EntityRuntime {
    pub fn new(
        defs: HashMap<String, EntityPropertyRuntime>,
        instances: HashMap<String, Vec<(String, EntityInstanceValues)>>,
    ) -> Self {
        Self { defs, instances }
    }

    pub fn contains(&self, instance_id: &str) -> bool {
        self.instances
            .values()
            .any(|list| list.iter().any(|(id, _)| id == instance_id))
    }

    pub fn find_mut(&mut self, instance_id: &str) -> Option<(&str, &mut EntityInstanceValues)> {
        for (def_id, list) in self.instances.iter_mut() {
            if let Some((_, values)) = list.iter_mut().find(|(id, _)| id == instance_id) {
                return Some((def_id.as_str(), values));
            }
        }
        None
    }

    pub fn create(
        &mut self,
        instance_id: &str,
        def_id: &str,
        values: EntityInstanceValues,
    ) -> FormulaResult<()> {
        let Some(properties) = self.defs.get(def_id).cloned() else {
            return Err(FormulaError::UnknownName(format!(
                "entity def {def_id} (referenced by create {instance_id})"
            )));
        };
        if self.contains(instance_id) {
            return Err(FormulaError::TypeMismatch {
                expected: "unique entity instance id".to_string(),
                found: instance_id.to_string(),
            });
        }
        let mut filled: EntityInstanceValues = properties
            .iter()
            .map(|(id, _, default, _)| (id.clone(), default.clone()))
            .collect();
        for (key, value) in values {
            let Some((_, kind, _, ref_def)) = properties.iter().find(|(id, _, _, _)| id == &key)
            else {
                return Err(FormulaError::UnknownName(format!(
                    "{key} (unknown property on entity def {def_id})"
                )));
            };
            if !kind.matches(&value) {
                return Err(FormulaError::TypeMismatch {
                    expected: format!("{} property {key}", kind.type_name()),
                    found: value.type_name().to_string(),
                });
            }
            if let (Some(target_def), Value::Choice(target_id)) = (ref_def, &value)
                && !target_id.is_empty()
                && !self
                    .instances
                    .get(target_def)
                    .is_some_and(|list| list.iter().any(|(id, _)| id == target_id))
            {
                return Err(FormulaError::UnknownName(format!(
                    "{target_id} (referenced by {instance_id}.{key}; no such instance in {target_def})"
                )));
            }
            filled.insert(key, value);
        }
        self.instances
            .entry(def_id.to_string())
            .or_default()
            .push((instance_id.to_string(), filled));
        Ok(())
    }

    pub fn find_prop(&self, instance_id: &str, property: &str) -> Option<Value> {
        if property.is_empty() {
            return self.contains(instance_id).then_some(Value::Num(1.0));
        }
        for list in self.instances.values() {
            if let Some((_, values)) = list.iter().find(|(id, _)| id == instance_id) {
                return values.get(property).cloned();
            }
        }
        None
    }

    pub fn referrers(&self, instance_id: &str) -> Vec<(String, String, String)> {
        let mut result = Vec::new();
        for (def_id, list) in &self.instances {
            for (id, values) in list {
                for (property, value) in values {
                    if value == &Value::Choice(instance_id.to_string()) {
                        result.push((def_id.clone(), id.clone(), property.clone()));
                    }
                }
            }
        }
        result
    }

    pub fn delete(&mut self, instance_id: &str) -> bool {
        for list in self.instances.values_mut() {
            if let Some(position) = list.iter().position(|(id, _)| id == instance_id) {
                list.remove(position);
                return true;
            }
        }
        false
    }
}

pub type SharedEntities = std::rc::Rc<std::cell::RefCell<EntityRuntime>>;
pub type ResolutionLog = std::rc::Rc<std::cell::RefCell<Vec<(String, Value)>>>;

pub fn shared_entities(runtime: EntityRuntime) -> SharedEntities {
    std::rc::Rc::new(std::cell::RefCell::new(runtime))
}

pub struct EvalContext {
    defs: HashMap<String, VariableDef>,
    values: HashMap<String, Value>,
    curves: HashMap<String, Curve>,
    duplicate_id: Option<String>,
    entities: SharedEntities,
    units: HashMap<String, UnitDef>,
    resolution_log: Option<ResolutionLog>,
    scheduler: Option<std::rc::Rc<std::cell::RefCell<crate::scheduler::Scheduler>>>,
}

fn check_value_constraints(def: &VariableDef, value: &Value) -> FormulaResult<()> {
    if def.kind == VarKind::Choice
        && !def.options.is_empty()
        && let Value::Choice(choice) = value
        && !def.options.iter().any(|o| o == choice)
    {
        return Err(FormulaError::UnknownName(format!(
            "{choice} (not in options for variable {})",
            def.id
        )));
    }
    Ok(())
}

pub use crate::formula::UnitDef;

fn resolve_base_unit(unit: &str, units: &HashMap<String, UnitDef>) -> FormulaResult<String> {
    let mut current = unit.to_string();
    let mut visited: Vec<String> = Vec::new();
    loop {
        if visited.contains(&current) {
            return Err(FormulaError::CircularReference(current));
        }
        visited.push(current.clone());
        match units.get(&current) {
            Some(def) => match &def.base {
                Some(base) => current = base.clone(),
                None => return Ok(current),
            },
            None => return Ok(current),
        }
    }
}

fn inferred_unit(
    ast: &crate::formula::Ast,
    defs: &HashMap<String, VariableDef>,
    units: &HashMap<String, UnitDef>,
) -> FormulaResult<Option<String>> {
    use crate::formula::{Ast, BinOp};
    match ast {
        Ast::Number(_) | Ast::Bool(_) | Ast::Choice(_) => Ok(None),
        Ast::Call { name, args } if name == "convert" => {
            if let Some(Ast::Choice(unit)) = args.get(2) {
                Ok(Some(resolve_base_unit(unit, units)?))
            } else {
                Ok(None)
            }
        }
        Ast::Call { .. } => Ok(None),
        Ast::Variable(name) => match defs.get(name).and_then(|def| def.unit.clone()) {
            Some(unit) => Ok(Some(resolve_base_unit(&unit, units)?)),
            None => Ok(None),
        },
        Ast::Neg(inner) => inferred_unit(inner, defs, units),
        Ast::Not(_) => Ok(None),
        Ast::Binary { op, left, right } => {
            let left_unit = inferred_unit(left, defs, units)?;
            let right_unit = inferred_unit(right, defs, units)?;
            match op {
                BinOp::Add | BinOp::Sub => {
                    if let (Some(l), Some(r)) = (&left_unit, &right_unit)
                        && l != r
                    {
                        return Err(FormulaError::TypeMismatch {
                            expected: format!("operands with matching units ({l})"),
                            found: r.clone(),
                        });
                    }
                    Ok(left_unit.or(right_unit))
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if let (Some(l), Some(r)) = (&left_unit, &right_unit)
                        && l != r
                    {
                        return Err(FormulaError::TypeMismatch {
                            expected: format!("compared units ({l})"),
                            found: r.clone(),
                        });
                    }
                    Ok(None)
                }
                BinOp::Mul | BinOp::Div | BinOp::Mod => {
                    if left_unit == right_unit && left_unit.is_some() {
                        Ok(left_unit)
                    } else {
                        Ok(None)
                    }
                }
                BinOp::And | BinOp::Or => Ok(None),
            }
        }
    }
}

fn check_literal_bounds(def: &VariableDef, value: &Value) -> FormulaResult<()> {
    if let Value::Num(n) = value {
        if let Some(FormulaOrValue::Literal(min)) = &def.min
            && *n < *min
        {
            return Err(FormulaError::Overflow(format!(
                "variable {} value {n} below minimum {min}",
                def.id
            )));
        }
        if let Some(FormulaOrValue::Literal(max)) = &def.max
            && *n > *max
        {
            return Err(FormulaError::Overflow(format!(
                "variable {} value {n} above maximum {max}",
                def.id
            )));
        }
    }
    Ok(())
}

impl EvalContext {
    pub fn new(
        defs: Vec<VariableDef>,
        values: HashMap<String, Value>,
        curves: HashMap<String, Curve>,
    ) -> Self {
        let mut map: HashMap<String, VariableDef> = HashMap::new();
        let mut duplicate_id: Option<String> = None;
        for def in defs {
            if map.contains_key(&def.id) && duplicate_id.is_none() {
                duplicate_id = Some(def.id.clone());
            }
            map.insert(def.id.clone(), def);
        }
        EvalContext {
            defs: map,
            values,
            curves,
            duplicate_id,
            entities: shared_entities(EntityRuntime::default()),
            units: HashMap::new(),
            resolution_log: None,
            scheduler: None,
        }
    }

    pub fn with_resolution_log(mut self, log: ResolutionLog) -> Self {
        self.resolution_log = Some(log);
        self
    }

    pub fn with_scheduler(
        mut self,
        scheduler: std::rc::Rc<std::cell::RefCell<crate::scheduler::Scheduler>>,
    ) -> Self {
        self.scheduler = Some(scheduler);
        self
    }

    pub fn scheduler_rc(
        &self,
    ) -> Option<std::rc::Rc<std::cell::RefCell<crate::scheduler::Scheduler>>> {
        self.scheduler.clone()
    }

    fn log_resolution(&self, name: &str, value: &Value) {
        if let Some(log) = &self.resolution_log {
            log.borrow_mut().push((name.to_string(), value.clone()));
        }
    }

    pub fn with_unit_defs(mut self, defs: Vec<UnitDef>) -> Self {
        self.units = defs.into_iter().map(|def| (def.id.clone(), def)).collect();
        self
    }

    pub fn with_entities(mut self, runtime: EntityRuntime) -> Self {
        self.entities = shared_entities(runtime);
        self
    }

    pub fn with_entities_shared(mut self, entities: SharedEntities) -> Self {
        self.entities = entities;
        self
    }

    pub fn entities_rc(&self) -> SharedEntities {
        self.entities.clone()
    }

    fn compute_aggregate(&self, spec: &AggregateSpec) -> FormulaResult<Value> {
        let runtime = self.entities.borrow();
        let instances = runtime.instances.get(&spec.entity).ok_or_else(|| {
            FormulaError::UnknownName(format!(
                "entity collection {} (no instances supplied)",
                spec.entity
            ))
        })?;
        let selected: Vec<&EntityInstanceValues> = instances
            .iter()
            .map(|(_, values)| values)
            .filter(|instance| match &spec.filter_property {
                None => true,
                Some(prop) => match &spec.filter_value {
                    Some(expected) => instance.get(prop) == Some(&Value::Choice(expected.clone())),
                    None => instance.get(prop) == Some(&Value::Bool(true)),
                },
            })
            .collect();
        if spec.op == AggregateOp::Count {
            return Ok(Value::Num(selected.len() as f64));
        }
        let mut values: Vec<f64> = Vec::new();
        for instance in &selected {
            match instance.get(&spec.property) {
                Some(Value::Num(n)) => values.push(*n),
                Some(other) => {
                    return Err(FormulaError::TypeMismatch {
                        expected: "number".to_string(),
                        found: other.type_name().to_string(),
                    });
                }
                None => {}
            }
        }
        match spec.op {
            AggregateOp::Sum => Ok(Value::Num(values.iter().sum())),
            AggregateOp::Avg => {
                if values.is_empty() {
                    Err(FormulaError::TypeMismatch {
                        expected: "at least one instance value".to_string(),
                        found: "none".to_string(),
                    })
                } else {
                    Ok(Value::Num(values.iter().sum::<f64>() / values.len() as f64))
                }
            }
            AggregateOp::Min => values
                .iter()
                .copied()
                .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.min(v))))
                .map(Value::Num)
                .ok_or_else(|| FormulaError::TypeMismatch {
                    expected: "at least one instance value".to_string(),
                    found: "none".to_string(),
                }),
            AggregateOp::Max => values
                .iter()
                .copied()
                .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |a| a.max(v))))
                .map(Value::Num)
                .ok_or_else(|| FormulaError::TypeMismatch {
                    expected: "at least one instance value".to_string(),
                    found: "none".to_string(),
                }),
            AggregateOp::Count => unreachable!(),
        }
    }

    pub fn validate(&self) -> FormulaResult<()> {
        if let Some(id) = &self.duplicate_id {
            return Err(FormulaError::TypeMismatch {
                expected: "unique variable ids".to_string(),
                found: format!("duplicate id {id}"),
            });
        }
        let mut sorted_ids: Vec<&String> = self.defs.keys().collect();
        sorted_ids.sort();
        for id in sorted_ids {
            let def = &self.defs[id];
            if !is_valid_identifier(&def.id) {
                return Err(FormulaError::TypeMismatch {
                    expected: "identifier matching [A-Za-z_][A-Za-z0-9_]* and not reserved"
                        .to_string(),
                    found: def.id.clone(),
                });
            }
            for bound in [&def.min, &def.max] {
                if let Some(FormulaOrValue::Formula(text)) = bound {
                    let ast = crate::formula::parse(text)?;
                    let mut referenced = Vec::new();
                    crate::formula::collect_variables(&ast, &mut referenced);
                    for name in &referenced {
                        if name == &def.id {
                            return Err(FormulaError::CircularReference(name.clone()));
                        }
                        match self.defs.get(name) {
                            None => {
                                return Err(FormulaError::UnknownName(format!(
                                    "{name} (referenced by bound of variable {})",
                                    def.id
                                )));
                            }
                            Some(other) if other.role != VarRole::Input => {
                                return Err(FormulaError::TypeMismatch {
                                    expected: "bound formulas reference input variables only"
                                        .to_string(),
                                    found: format!("{name} is {:?}", other.role),
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            match def.role {
                VarRole::Derived => {
                    if def.aggregate.is_some() {
                        if def.formula.is_some() {
                            return Err(FormulaError::TypeMismatch {
                                expected: format!(
                                    "formula or aggregate (not both) for derived variable {}",
                                    def.id
                                ),
                                found: "both present".to_string(),
                            });
                        }
                        if def.default.is_some() {
                            return Err(FormulaError::TypeMismatch {
                                expected: format!("no default for derived variable {}", def.id),
                                found: "default present".to_string(),
                            });
                        }
                    } else if def.formula.is_none() {
                        return Err(FormulaError::TypeMismatch {
                            expected: format!("formula for derived variable {}", def.id),
                            found: "none".to_string(),
                        });
                    }
                    if def.default.is_some() {
                        return Err(FormulaError::TypeMismatch {
                            expected: format!("no default for derived variable {}", def.id),
                            found: "default present".to_string(),
                        });
                    }
                    if let Some(formula) = &def.formula {
                        let ast = crate::formula::parse(formula)?;
                        inferred_unit(&ast, &self.defs, &self.units)?;
                        let mut referenced = Vec::new();
                        crate::formula::collect_variables(&ast, &mut referenced);
                        for name in &referenced {
                            if name == &def.id {
                                return Err(FormulaError::CircularReference(name.clone()));
                            }
                            if !self.defs.contains_key(name) {
                                return Err(FormulaError::UnknownName(format!(
                                    "{name} (referenced by derived variable {})",
                                    def.id
                                )));
                            }
                        }
                    }
                }
                VarRole::Input | VarRole::State => {
                    let Some(default) = &def.default else {
                        return Err(FormulaError::TypeMismatch {
                            expected: format!("default for variable {}", def.id),
                            found: "none".to_string(),
                        });
                    };
                    if !def.kind.matches(default) {
                        return Err(FormulaError::TypeMismatch {
                            expected: format!("{} variable {}", def.kind.type_name(), def.id),
                            found: default.type_name().to_string(),
                        });
                    }
                    if let Value::Num(n) = default
                        && !n.is_finite()
                    {
                        return Err(FormulaError::Overflow(format!(
                            "variable {} default is not finite",
                            def.id
                        )));
                    }
                    check_value_constraints(def, default)?;
                    check_literal_bounds(def, default)?;
                    if def.kind == VarKind::Choice && !def.options.is_empty() {
                        let Value::Choice(choice) = default else {
                            unreachable!()
                        };
                        if !def.options.iter().any(|o| o == choice) {
                            return Err(FormulaError::UnknownName(format!(
                                "{} (choice not in options for {})",
                                choice, def.id
                            )));
                        }
                    }
                }
            }
            if def.role == VarRole::State {
                let mut texts: Vec<String> = Vec::new();
                if let Some(when) = &def.reset_when {
                    texts.push(when.clone());
                }
                for update in &def.updates {
                    match &update.effect {
                        Effect::Add { value, .. }
                        | Effect::Subtract { value, .. }
                        | Effect::Multiply { value, .. }
                        | Effect::Set { value, .. } => {
                            if let FormulaOrValue::Formula(text) = value {
                                texts.push(text.clone());
                            }
                        }
                        Effect::GrantItem { quantity, .. }
                        | Effect::ConsumeItem { quantity, .. } => match quantity {
                            crate::sources::GrantQuantity::Amount(field) => {
                                if let FormulaOrValue::Formula(text) = field {
                                    texts.push(text.clone());
                                }
                            }
                            crate::sources::GrantQuantity::Range { min, max } => {
                                for field in [min, max] {
                                    if let FormulaOrValue::Formula(text) = field {
                                        texts.push(text.clone());
                                    }
                                }
                            }
                        },
                        Effect::SellItem {
                            quantity, value, ..
                        } => {
                            match quantity {
                                crate::sources::GrantQuantity::Amount(field) => {
                                    if let FormulaOrValue::Formula(text) = field {
                                        texts.push(text.clone());
                                    }
                                }
                                crate::sources::GrantQuantity::Range { min, max } => {
                                    for field in [min, max] {
                                        if let FormulaOrValue::Formula(text) = field {
                                            texts.push(text.clone());
                                        }
                                    }
                                }
                            }
                            if let FormulaOrValue::Formula(text) = value {
                                texts.push(text.clone());
                            }
                        }
                        Effect::SetEntityProperty { value, .. }
                        | Effect::AddEntityProperty { value, .. } => {
                            if let FormulaOrValue::Formula(text) = value {
                                texts.push(text.clone());
                            }
                        }
                        Effect::CreateEntity { values, .. } => {
                            for field in values.values() {
                                if let FormulaOrValue::Formula(text) = field {
                                    texts.push(text.clone());
                                }
                            }
                        }
                        Effect::SellAllItems { prices, .. } => {
                            for price in prices {
                                if let FormulaOrValue::Formula(text) = &price.value {
                                    texts.push(text.clone());
                                }
                            }
                        }
                        Effect::Transfer { amount, .. } => {
                            if let FormulaOrValue::Formula(text) = amount {
                                texts.push(text.clone());
                            }
                        }
                        Effect::DeleteEntity { .. } | Effect::CancelEvent { .. } => {}
                        Effect::TriggerSource { .. } => {}
                    }
                }
                for text in &texts {
                    let ast = crate::formula::parse(text)?;
                    let mut referenced = Vec::new();
                    crate::formula::collect_variables(&ast, &mut referenced);
                    const ROLL_NAMES: &[&str] = &[
                        "roll_value",
                        "roll_kept",
                        "success",
                        "critical_success",
                        "critical_failure",
                        "selected_outcome",
                    ];
                    for name in &referenced {
                        if ROLL_NAMES.contains(&name.as_str()) {
                            return Err(FormulaError::UnknownName(format!(
                                "{name} is not available in state updates for {}",
                                def.id
                            )));
                        }
                    }
                }
            }
        }
        fn visit_derived(
            id: &str,
            graph: &HashMap<String, Vec<String>>,
            colors: &mut HashMap<String, u8>,
        ) -> FormulaResult<()> {
            match colors.get(id).copied().unwrap_or(0) {
                1 => return Err(FormulaError::CircularReference(id.to_string())),
                2 => return Ok(()),
                _ => {}
            }
            colors.insert(id.to_string(), 1);
            if let Some(next) = graph.get(id) {
                for target in next {
                    visit_derived(target, graph, colors)?;
                }
            }
            colors.insert(id.to_string(), 2);
            Ok(())
        }
        let mut graph: HashMap<String, Vec<String>> = HashMap::new();
        for def in self.defs.values() {
            if def.role == VarRole::Derived
                && let Some(formula) = &def.formula
            {
                let ast = crate::formula::parse(formula)?;
                let mut referenced = Vec::new();
                crate::formula::collect_variables(&ast, &mut referenced);
                graph.insert(
                    def.id.clone(),
                    referenced
                        .into_iter()
                        .filter(|name| {
                            self.defs
                                .get(name)
                                .is_some_and(|d| d.role == VarRole::Derived)
                        })
                        .collect(),
                );
            }
        }
        let mut colors: HashMap<String, u8> = HashMap::new();
        let mut derived_ids: Vec<&String> = graph.keys().collect();
        derived_ids.sort();
        for id in derived_ids {
            visit_derived(id, &graph, &mut colors)?;
        }
        Ok(())
    }

    fn eval_bound(&self, bound: &FormulaOrValue) -> FormulaResult<f64> {
        match bound {
            FormulaOrValue::Literal(v) => {
                if v.is_finite() {
                    Ok(*v)
                } else {
                    Err(FormulaError::Overflow(
                        "bound literal is not finite".to_string(),
                    ))
                }
            }
            FormulaOrValue::Formula(text) => {
                let resolver = |name: &str| -> FormulaResult<Value> {
                    let def = self
                        .defs
                        .get(name)
                        .ok_or_else(|| FormulaError::UnknownName(name.to_string()))?;
                    if def.role != VarRole::Input {
                        return Err(FormulaError::TypeMismatch {
                            expected: "bound formulas reference input variables only".to_string(),
                            found: format!("{} is {:?}", name, def.role),
                        });
                    }
                    match self.values.get(name) {
                        Some(v) => Ok(v.clone()),
                        None => def.default.clone().ok_or_else(|| {
                            FormulaError::UnknownName(format!("{name} (no value and no default)"))
                        }),
                    }
                };
                let value = self.eval_with_context(text, &resolver)?;
                value.as_num().ok_or_else(|| FormulaError::TypeMismatch {
                    expected: "number".to_string(),
                    found: value.type_name().to_string(),
                })
            }
        }
    }

    fn check_bounds(&self, def: &VariableDef, value: &Value) -> FormulaResult<()> {
        if let Value::Num(n) = value {
            if let Some(min) = &def.min {
                let min = self.eval_bound(min)?;
                if *n < min {
                    return Err(FormulaError::Overflow(format!(
                        "variable {} value {n} below minimum {min}",
                        def.id
                    )));
                }
            }
            if let Some(max) = &def.max {
                let max = self.eval_bound(max)?;
                if *n > max {
                    return Err(FormulaError::Overflow(format!(
                        "variable {} value {n} above maximum {max}",
                        def.id
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn resolve(&self, name: &str) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        self.resolve_inner(name, &visiting)
    }

    fn eval_with_context(
        &self,
        text: &str,
        resolver: &dyn Fn(&str) -> FormulaResult<Value>,
    ) -> FormulaResult<Value> {
        let entities = self.entities.clone();
        let lookup: crate::formula::EntityLookup =
            std::rc::Rc::new(move |id: &str, property: &str| {
                entities.borrow().find_prop(id, property)
            });
        crate::formula::with_entity_context(Some(lookup), Some(self.units.clone()), || {
            eval_formula(text, resolver, &self.curves)
        })
    }

    pub fn eval(&self, text: &str) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        let resolver = |name: &str| self.resolve_inner(name, &visiting);
        self.eval_with_context(text, &resolver)
    }

    pub fn eval_dynamic(
        &self,
        text: &str,
        state: &HashMap<String, Value>,
        roll: &HashMap<String, Value>,
    ) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        let resolver = |name: &str| self.resolve_dynamic(name, state, roll, &visiting);
        self.eval_with_context(text, &resolver)
    }

    fn resolve_dynamic(
        &self,
        name: &str,
        state: &HashMap<String, Value>,
        roll: &HashMap<String, Value>,
        visiting: &RefCell<HashSet<String>>,
    ) -> FormulaResult<Value> {
        if let Some(v) = roll.get(name) {
            self.log_resolution(name, v);
            return Ok(v.clone());
        }
        if let Some(v) = state.get(name) {
            self.log_resolution(name, v);
            return Ok(v.clone());
        }
        let def = self
            .defs
            .get(name)
            .ok_or_else(|| FormulaError::UnknownName(name.to_string()))?;
        if let Some(spec) = &def.aggregate {
            let value = self.compute_aggregate(spec)?;
            if !def.kind.matches(&value) {
                return Err(FormulaError::TypeMismatch {
                    expected: format!("{} variable {}", def.kind.type_name(), name),
                    found: value.type_name().to_string(),
                });
            }
            check_value_constraints(def, &value)?;
            self.check_bounds(def, &value)?;
            self.log_resolution(name, &value);
            return Ok(value);
        }
        let value = match def.role {
            VarRole::Derived => {
                if visiting.borrow().len() > 512 {
                    return Err(FormulaError::Overflow(
                        "derived variable chain exceeds 512 levels".to_string(),
                    ));
                }
                if !visiting.borrow_mut().insert(name.to_string()) {
                    return Err(FormulaError::CircularReference(name.to_string()));
                }
                let formula = def
                    .formula
                    .clone()
                    .ok_or_else(|| FormulaError::TypeMismatch {
                        expected: format!("formula for derived variable {name}"),
                        found: "none".to_string(),
                    })?;
                let resolver = |inner: &str| self.resolve_dynamic(inner, state, roll, visiting);
                let result = self.eval_with_context(&formula, &resolver);
                visiting.borrow_mut().remove(name);
                result?
            }
            VarRole::Input | VarRole::State => match self.values.get(name) {
                Some(v) => v.clone(),
                None => def.default.clone().ok_or_else(|| {
                    FormulaError::UnknownName(format!("{name} (no value and no default)"))
                })?,
            },
        };
        if !def.kind.matches(&value) {
            return Err(FormulaError::TypeMismatch {
                expected: format!("{} variable {}", def.kind.type_name(), name),
                found: value.type_name().to_string(),
            });
        }
        check_value_constraints(def, &value)?;
        self.check_bounds(def, &value)?;
        self.log_resolution(name, &value);
        Ok(value)
    }

    fn resolve_inner(
        &self,
        name: &str,
        visiting: &RefCell<HashSet<String>>,
    ) -> FormulaResult<Value> {
        let def = self
            .defs
            .get(name)
            .ok_or_else(|| FormulaError::UnknownName(name.to_string()))?;
        if let Some(spec) = &def.aggregate {
            let value = self.compute_aggregate(spec)?;
            if !def.kind.matches(&value) {
                return Err(FormulaError::TypeMismatch {
                    expected: format!("{} variable {}", def.kind.type_name(), name),
                    found: value.type_name().to_string(),
                });
            }
            check_value_constraints(def, &value)?;
            self.check_bounds(def, &value)?;
            self.log_resolution(name, &value);
            return Ok(value);
        }
        let value = match def.role {
            VarRole::Derived => {
                if visiting.borrow().len() > 512 {
                    return Err(FormulaError::Overflow(
                        "derived variable chain exceeds 512 levels".to_string(),
                    ));
                }
                if !visiting.borrow_mut().insert(name.to_string()) {
                    return Err(FormulaError::CircularReference(name.to_string()));
                }
                let formula = def
                    .formula
                    .clone()
                    .ok_or_else(|| FormulaError::TypeMismatch {
                        expected: format!("formula for derived variable {name}"),
                        found: "none".to_string(),
                    })?;
                let resolver = |inner: &str| self.resolve_inner(inner, visiting);
                let result = self.eval_with_context(&formula, &resolver);
                visiting.borrow_mut().remove(name);
                result?
            }
            VarRole::Input | VarRole::State => match self.values.get(name) {
                Some(v) => v.clone(),
                None => def.default.clone().ok_or_else(|| {
                    FormulaError::UnknownName(format!("{name} (no value and no default)"))
                })?,
            },
        };
        if !def.kind.matches(&value) {
            return Err(FormulaError::TypeMismatch {
                expected: format!("{} variable {}", def.kind.type_name(), name),
                found: value.type_name().to_string(),
            });
        }
        check_value_constraints(def, &value)?;
        self.check_bounds(def, &value)?;
        self.log_resolution(name, &value);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(defs: Vec<VariableDef>, values: &[(&str, Value)]) -> EvalContext {
        EvalContext::new(
            defs,
            values
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            HashMap::new(),
        )
    }

    #[test]
    fn derived_chain_matches_sale_price_case() {
        let c = ctx(
            vec![
                VariableDef::input("base_price", VarKind::Number, Value::Num(250.0)),
                VariableDef::input("rarity_multiplier", VarKind::Number, Value::Num(1.5)),
                VariableDef::derived(
                    "sell_value",
                    VarKind::Number,
                    "round(base_price * rarity_multiplier)",
                ),
            ],
            &[],
        );
        c.validate().unwrap();
        assert_eq!(c.resolve("sell_value").unwrap(), Value::Num(375.0));
    }

    #[test]
    fn scenario_value_overrides_default() {
        let c = ctx(
            vec![
                VariableDef::input("level", VarKind::Number, Value::Num(3.0)),
                VariableDef::state("wins", VarKind::Number, Value::Num(0.0)),
            ],
            &[("level", Value::Num(7.0)), ("wins", Value::Num(2.0))],
        );
        assert_eq!(c.resolve("level").unwrap(), Value::Num(7.0));
        assert_eq!(c.resolve("wins").unwrap(), Value::Num(2.0));
    }

    #[test]
    fn circular_derived_rejected() {
        let c = ctx(
            vec![
                VariableDef::derived("a", VarKind::Number, "b + 1"),
                VariableDef::derived("b", VarKind::Number, "a + 1"),
            ],
            &[],
        );
        assert!(matches!(
            c.resolve("a"),
            Err(FormulaError::CircularReference(_))
        ));
    }

    #[test]
    fn validate_rejects_derived_default_and_bad_choice() {
        let mut bad = VariableDef::derived("pity_chance", VarKind::Number, "0.05");
        bad.default = Some(Value::Num(0.05));
        let c = ctx(vec![bad], &[]);
        assert!(c.validate().is_err());

        let mut choice = VariableDef::input(
            "season",
            VarKind::Choice,
            Value::Choice("spring".to_string()),
        );
        choice.options = vec!["winter".to_string(), "summer".to_string()];
        let c = ctx(vec![choice], &[]);
        assert!(c.validate().is_err());
    }

    #[test]
    fn kind_mismatch_and_unknown_name_error() {
        let c = ctx(
            vec![VariableDef::derived("flag", VarKind::Number, "true")],
            &[],
        );
        assert!(matches!(
            c.resolve("flag"),
            Err(FormulaError::TypeMismatch { .. })
        ));
        let c = ctx(vec![], &[]);
        assert!(matches!(
            c.resolve("missing"),
            Err(FormulaError::UnknownName(_))
        ));
    }

    #[test]
    fn identifier_validation_rules() {
        assert!(is_valid_identifier("level"));
        assert!(is_valid_identifier("_xp2"));
        assert!(!is_valid_identifier("player-level"));
        assert!(!is_valid_identifier("2level"));
        assert!(!is_valid_identifier(""));
        assert!(!is_valid_identifier("if"));
        assert!(!is_valid_identifier("success"));

        let c = ctx(
            vec![VariableDef::input(
                "player-level",
                VarKind::Number,
                Value::Num(1.0),
            )],
            &[],
        );
        assert!(c.validate().is_err());
    }

    #[test]
    fn validate_rejects_unknown_and_self_references() {
        let unknown = ctx(
            vec![VariableDef::derived("bad", VarKind::Number, "missing + 1")],
            &[],
        );
        assert!(matches!(
            unknown.validate(),
            Err(FormulaError::UnknownName(_))
        ));

        let self_ref = ctx(
            vec![VariableDef::derived("loop", VarKind::Number, "loop + 1")],
            &[],
        );
        assert!(matches!(
            self_ref.validate(),
            Err(FormulaError::CircularReference(_))
        ));

        let malformed = ctx(
            vec![VariableDef::derived("broken", VarKind::Number, "1 +")],
            &[],
        );
        assert!(malformed.validate().is_err());
    }

    #[test]
    fn validate_rejects_roll_references_in_state_updates() {
        let mut counter = VariableDef::state("counter", VarKind::Number, Value::Num(0.0));
        counter.updates = vec![StateUpdate {
            on: UpdateTrigger::Attempt,
            effect: Effect::Add {
                variable: "counter".to_string(),
                value: FormulaOrValue::formula("roll_value"),
            },
        }];
        let c = ctx(vec![counter], &[]);
        assert!(matches!(c.validate(), Err(FormulaError::UnknownName(_))));

        let mut reset = VariableDef::state("other", VarKind::Number, Value::Num(0.0));
        reset.reset_when = Some("success".to_string());
        let c = ctx(vec![reset], &[]);
        assert!(c.validate().is_err());
    }

    #[test]
    fn aggregates_compute_over_entities() {
        let mut total = VariableDef::derived("total_spending", VarKind::Number, "0");
        total.formula = None;
        total.aggregate = Some(AggregateSpec {
            entity: "customer".to_string(),
            property: "spending".to_string(),
            op: AggregateOp::Sum,
            filter_property: None,
            filter_value: None,
        });
        let mut active = VariableDef::derived("active_count", VarKind::Number, "0");
        active.formula = None;
        active.aggregate = Some(AggregateSpec {
            entity: "customer".to_string(),
            property: String::new(),
            op: AggregateOp::Count,
            filter_property: Some("active".to_string()),
            filter_value: None,
        });
        let mut avg = VariableDef::derived("avg_spending", VarKind::Number, "0");
        avg.formula = None;
        avg.aggregate = Some(AggregateSpec {
            entity: "customer".to_string(),
            property: "spending".to_string(),
            op: AggregateOp::Avg,
            filter_property: Some("active".to_string()),
            filter_value: None,
        });
        let inst = |id: &str, spending: f64, active: bool| {
            (
                id.to_string(),
                HashMap::from([
                    ("spending".to_string(), Value::Num(spending)),
                    ("active".to_string(), Value::Bool(active)),
                ]),
            )
        };
        let entities = EntityRuntime::new(
            HashMap::new(),
            [(
                "customer".to_string(),
                vec![
                    inst("c1", 10.0, true),
                    inst("c2", 20.0, true),
                    inst("c3", 99.0, false),
                ],
            )]
            .into_iter()
            .collect(),
        );
        let c = ctx(vec![total, active, avg], &[]).with_entities(entities);
        assert!(c.validate().is_ok());
        assert_eq!(c.resolve("total_spending").unwrap(), Value::Num(129.0));
        assert_eq!(c.resolve("active_count").unwrap(), Value::Num(2.0));
        assert_eq!(c.resolve("avg_spending").unwrap(), Value::Num(15.0));
    }

    #[test]
    fn unit_mismatch_in_derived_formula_is_rejected() {
        let mut gold = VariableDef::input("gold", VarKind::Number, Value::Num(1.0));
        gold.unit = Some("gold".to_string());
        let mut seconds = VariableDef::input("seconds", VarKind::Number, Value::Num(1.0));
        seconds.unit = Some("s".to_string());
        let bad = VariableDef::derived("bad", VarKind::Number, "gold + seconds");
        let c = ctx(vec![gold.clone(), seconds.clone(), bad], &[]);
        assert!(c.validate().is_err());
        let mut ok = VariableDef::derived("ok", VarKind::Number, "gold + 5");
        ok.formula = Some("gold + 5".to_string());
        let c = ctx(vec![gold.clone(), seconds.clone(), ok], &[]);
        assert!(c.validate().is_ok());

        let mut minutes = VariableDef::input("minutes", VarKind::Number, Value::Num(1.0));
        minutes.unit = Some("min".to_string());
        let mixed = VariableDef::derived("mixed", VarKind::Number, "minutes + seconds");
        let units = vec![
            UnitDef {
                id: "min".to_string(),
                base: Some("s".to_string()),
                factor: 60.0,
            },
            UnitDef {
                id: "s".to_string(),
                base: None,
                factor: 1.0,
            },
        ];
        let c = ctx(vec![gold.clone(), seconds, minutes.clone(), mixed], &[])
            .with_unit_defs(units.clone());
        assert!(c.validate().is_ok());
        let bad_mix = VariableDef::derived("bad_mix", VarKind::Number, "gold + minutes");
        let c = ctx(vec![gold, minutes, bad_mix], &[]).with_unit_defs(units);
        assert!(c.validate().is_err());
    }

    #[test]
    fn references_validate_and_filter_aggregates() {
        let mut runtime = EntityRuntime::new(
            [
                (
                    "line".to_string(),
                    vec![(
                        "label".to_string(),
                        VarKind::Choice,
                        Value::Choice("main".to_string()),
                        None,
                    )],
                ),
                (
                    "machine".to_string(),
                    vec![
                        ("rate".to_string(), VarKind::Number, Value::Num(0.0), None),
                        (
                            "line_ref".to_string(),
                            VarKind::Reference,
                            Value::Choice(String::new()),
                            Some("line".to_string()),
                        ),
                    ],
                ),
            ]
            .into_iter()
            .collect(),
            HashMap::new(),
        );
        runtime
            .create(
                "line-1",
                "line",
                HashMap::from([("label".to_string(), Value::Choice("main".to_string()))]),
            )
            .unwrap();
        let bad = runtime.create(
            "machine-x",
            "machine",
            HashMap::from([
                ("rate".to_string(), Value::Num(5.0)),
                ("line_ref".to_string(), Value::Choice("nope".to_string())),
            ]),
        );
        assert!(bad.is_err());
        runtime
            .create(
                "machine-1",
                "machine",
                HashMap::from([
                    ("rate".to_string(), Value::Num(6.0)),
                    ("line_ref".to_string(), Value::Choice("line-1".to_string())),
                ]),
            )
            .unwrap();
        runtime
            .create(
                "machine-2",
                "machine",
                HashMap::from([
                    ("rate".to_string(), Value::Num(4.0)),
                    ("line_ref".to_string(), Value::Choice(String::new())),
                ]),
            )
            .unwrap();
        let referrers = runtime.referrers("line-1");
        assert_eq!(referrers.len(), 1);
        assert_eq!(referrers[0].1, "machine-1");

        let mut total = VariableDef::derived("line_rate", VarKind::Number, "0");
        total.formula = None;
        total.aggregate = Some(AggregateSpec {
            entity: "machine".to_string(),
            property: "rate".to_string(),
            op: AggregateOp::Sum,
            filter_property: Some("line_ref".to_string()),
            filter_value: Some("line-1".to_string()),
        });
        let c = ctx(vec![total], &[]).with_entities(runtime);
        assert_eq!(c.resolve("line_rate").unwrap(), Value::Num(6.0));
    }

    #[test]
    fn aggregates_are_order_independent_and_fresh() {
        let mut total = VariableDef::derived("total", VarKind::Number, "0");
        total.formula = None;
        total.aggregate = Some(AggregateSpec {
            entity: "customer".to_string(),
            property: "spending".to_string(),
            op: AggregateOp::Sum,
            filter_property: None,
            filter_value: None,
        });
        let mk = |order: &[f64]| {
            EntityRuntime::new(
                HashMap::new(),
                [(
                    "customer".to_string(),
                    order
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            (
                                format!("c{i}"),
                                HashMap::from([("spending".to_string(), Value::Num(*v))]),
                            )
                        })
                        .collect(),
                )]
                .into_iter()
                .collect(),
            )
        };
        let forward = ctx(vec![total.clone()], &[]).with_entities(mk(&[1.5, 2.25, 100.0, 0.75]));
        let reversed = ctx(vec![total], &[]).with_entities(mk(&[0.75, 100.0, 2.25, 1.5]));
        assert_eq!(
            forward.resolve("total").unwrap(),
            reversed.resolve("total").unwrap()
        );
        assert_eq!(forward.resolve("total").unwrap(), Value::Num(104.5));
    }

    #[test]
    fn prop_exists_and_convert_traverse_relationships() {
        let runtime = EntityRuntime::new(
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
                vec![(
                    "c1".to_string(),
                    HashMap::from([
                        ("spending".to_string(), Value::Num(10.0)),
                        ("active".to_string(), Value::Bool(true)),
                    ]),
                )],
            )]
            .into_iter()
            .collect(),
        );
        let units = vec![UnitDef {
            id: "min".to_string(),
            base: Some("s".to_string()),
            factor: 60.0,
        }];
        let derived = VariableDef::derived(
            "traversed",
            VarKind::Number,
            "prop(\"c1\", \"spending\") + convert(2, \"min\", \"s\")",
        );
        let c = ctx(vec![derived], &[])
            .with_entities(runtime)
            .with_unit_defs(units);
        assert_eq!(c.resolve("traversed").unwrap(), Value::Num(130.0));
        assert_eq!(c.eval("exists(\"c1\")").unwrap(), Value::Bool(true));
        assert_eq!(c.eval("exists(\"ghost\")").unwrap(), Value::Bool(false));
        let chained = ctx(vec![], &[]).with_unit_defs(vec![
            UnitDef {
                id: "min".to_string(),
                base: Some("s".to_string()),
                factor: 60.0,
            },
            UnitDef {
                id: "ms".to_string(),
                base: Some("s".to_string()),
                factor: 0.001,
            },
            UnitDef {
                id: "s".to_string(),
                base: None,
                factor: 1.0,
            },
        ]);
        assert_eq!(
            chained.eval("convert(2, \"min\", \"ms\")").unwrap(),
            Value::Num(120_000.0)
        );
        assert!(chained.eval("convert(1, \"min\", \"gold\")").is_err());
        assert!(c.eval("prop(\"ghost\", \"spending\")").is_err());
    }

    #[test]
    fn validate_enforces_bounds_options_duplicates_and_cycles() {
        let mut bounded = VariableDef::input("level", VarKind::Number, Value::Num(99.0));
        bounded.min = Some(FormulaOrValue::literal(1.0));
        bounded.max = Some(FormulaOrValue::literal(50.0));
        let c = ctx(vec![bounded.clone()], &[]);
        assert!(c.validate().is_err());

        bounded.default = Some(Value::Num(10.0));
        let c = ctx(vec![bounded], &[("level", Value::Num(99.0))]);
        assert!(c.validate().is_ok());
        assert!(matches!(c.resolve("level"), Err(FormulaError::Overflow(_))));

        let mut capped = VariableDef::input("score", VarKind::Number, Value::Num(0.0));
        capped.max = Some(FormulaOrValue::formula("level * 2"));
        let level = VariableDef::input("level", VarKind::Number, Value::Num(10.0));
        let c = ctx(
            vec![level.clone(), capped.clone()],
            &[("score", Value::Num(25.0))],
        );
        assert!(c.validate().is_ok());
        assert!(matches!(c.resolve("score"), Err(FormulaError::Overflow(_))));
        let c = ctx(vec![level, capped.clone()], &[("score", Value::Num(20.0))]);
        assert_eq!(c.resolve("score").unwrap(), Value::Num(20.0));
        let mut self_bound = capped;
        self_bound.max = Some(FormulaOrValue::formula("score + 1"));
        let c = ctx(vec![self_bound], &[]);
        assert!(c.validate().is_err());

        let mut choice = VariableDef::input(
            "season",
            VarKind::Choice,
            Value::Choice("winter".to_string()),
        );
        choice.options = vec!["winter".to_string(), "summer".to_string()];
        let c = ctx(
            vec![choice],
            &[("season", Value::Choice("spring".to_string()))],
        );
        assert!(c.validate().is_ok());
        assert!(matches!(
            c.resolve("season"),
            Err(FormulaError::UnknownName(_))
        ));

        let dup = ctx(
            vec![
                VariableDef::input("x", VarKind::Number, Value::Num(1.0)),
                VariableDef::input("x", VarKind::Number, Value::Num(2.0)),
            ],
            &[],
        );
        assert!(dup.validate().is_err());

        let cycle = ctx(
            vec![
                VariableDef::derived("a", VarKind::Number, "b + 1"),
                VariableDef::derived("b", VarKind::Number, "a + 1"),
            ],
            &[],
        );
        assert!(matches!(
            cycle.validate(),
            Err(FormulaError::CircularReference(_))
        ));
    }

    #[test]
    fn formula_or_value_resolves_literal_and_formula() {
        let c = ctx(
            vec![
                VariableDef::input("base_price", VarKind::Number, Value::Num(250.0)),
                VariableDef::derived("sell_value", VarKind::Number, "round(base_price * 1.5)"),
            ],
            &[],
        );
        assert_eq!(
            FormulaOrValue::literal(9.0).resolve_number(&c).unwrap(),
            9.0
        );
        assert_eq!(
            FormulaOrValue::formula("sell_value + 25")
                .resolve_number(&c)
                .unwrap(),
            400.0
        );
        assert!(!FormulaOrValue::literal(1.0).is_formula());
        assert!(FormulaOrValue::formula("1").is_formula());
        assert!(FormulaOrValue::literal(f64::NAN).resolve(&c).is_err());
        assert!(FormulaOrValue::formula("true").resolve_number(&c).is_err());
        assert!(FormulaOrValue::formula("missing + 1").resolve(&c).is_err());
    }

    #[test]
    fn formula_or_value_serde_round_trip() {
        let literal: FormulaOrValue = serde_json::from_str("250").unwrap();
        assert_eq!(literal, FormulaOrValue::Literal(250.0));
        let formula: FormulaOrValue = serde_json::from_str("\"base_price * 1.5\"").unwrap();
        assert_eq!(formula, FormulaOrValue::formula("base_price * 1.5"));
        assert_eq!(serde_json::to_string(&literal).unwrap(), "250.0");
    }
}
