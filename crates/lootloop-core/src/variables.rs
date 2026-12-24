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
}

impl VarKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            VarKind::Number => "number",
            VarKind::Bool => "boolean",
            VarKind::Choice => "choice",
        }
    }

    pub fn matches(&self, value: &Value) -> bool {
        matches!(
            (self, value),
            (VarKind::Number, Value::Num(_))
                | (VarKind::Bool, Value::Bool(_))
                | (VarKind::Choice, Value::Choice(_))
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
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub formula: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub updates: Vec<StateUpdate>,
    #[serde(default)]
    pub reset_when: Option<String>,
    #[serde(default)]
    pub reset_run_start: bool,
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

pub struct EvalContext {
    defs: HashMap<String, VariableDef>,
    values: HashMap<String, Value>,
    curves: HashMap<String, Curve>,
}

impl EvalContext {
    pub fn new(
        defs: Vec<VariableDef>,
        values: HashMap<String, Value>,
        curves: HashMap<String, Curve>,
    ) -> Self {
        EvalContext {
            defs: defs.into_iter().map(|d| (d.id.clone(), d)).collect(),
            values,
            curves,
        }
    }

    pub fn validate(&self) -> FormulaResult<()> {
        for def in self.defs.values() {
            if !is_valid_identifier(&def.id) {
                return Err(FormulaError::TypeMismatch {
                    expected: "identifier matching [A-Za-z_][A-Za-z0-9_]* and not reserved"
                        .to_string(),
                    found: def.id.clone(),
                });
            }
            match def.role {
                VarRole::Derived => {
                    if def.formula.is_none() {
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
                        Effect::GrantItem { quantity, .. } => match quantity {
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
        Ok(())
    }

    pub fn resolve(&self, name: &str) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        self.resolve_inner(name, &visiting)
    }

    pub fn eval(&self, text: &str) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        let resolver = |name: &str| self.resolve_inner(name, &visiting);
        eval_formula(text, &resolver, &self.curves)
    }

    pub fn eval_dynamic(
        &self,
        text: &str,
        state: &HashMap<String, Value>,
        roll: &HashMap<String, Value>,
    ) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        let resolver = |name: &str| self.resolve_dynamic(name, state, roll, &visiting);
        eval_formula(text, &resolver, &self.curves)
    }

    fn resolve_dynamic(
        &self,
        name: &str,
        state: &HashMap<String, Value>,
        roll: &HashMap<String, Value>,
        visiting: &RefCell<HashSet<String>>,
    ) -> FormulaResult<Value> {
        if let Some(v) = roll.get(name) {
            return Ok(v.clone());
        }
        if let Some(v) = state.get(name) {
            return Ok(v.clone());
        }
        let def = self
            .defs
            .get(name)
            .ok_or_else(|| FormulaError::UnknownName(name.to_string()))?;
        let value = match def.role {
            VarRole::Derived => {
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
                let result = eval_formula(&formula, &resolver, &self.curves);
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
        let value = match def.role {
            VarRole::Derived => {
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
                let result = eval_formula(&formula, &resolver, &self.curves);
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
