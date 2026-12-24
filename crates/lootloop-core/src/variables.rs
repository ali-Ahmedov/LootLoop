use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::formula::{Curve, FormulaError, FormulaResult, Value, eval_formula};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarRole {
    Input,
    Derived,
    State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarKind {
    Number,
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

#[derive(Debug, Clone, PartialEq)]
pub struct VariableDef {
    pub id: String,
    pub role: VarRole,
    pub kind: VarKind,
    pub default: Option<Value>,
    pub formula: Option<String>,
    pub options: Vec<String>,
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
        }
    }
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
        }
        Ok(())
    }

    pub fn resolve(&self, name: &str) -> FormulaResult<Value> {
        let visiting: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
        self.resolve_inner(name, &visiting)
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
}
