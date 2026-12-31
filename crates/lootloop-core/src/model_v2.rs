use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::formula::{Curve, Interpolation, Value};
use crate::scenarios::ScenarioDef;
use crate::sources::SourceDef;
use crate::variables::VariableDef;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ItemPropertyValue {
    Literal { literal: Value },
    Formula { formula: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemV2 {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(default)]
    pub properties: HashMap<String, ItemPropertyValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryV2 {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveDef {
    pub id: String,
    pub points: Vec<CurvePoint>,
    pub interpolation: Interpolation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub inputs: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetAssertion {
    pub id: String,
    pub scenario_id: String,
    pub variable: String,
    #[serde(default = "default_assert_stat")]
    pub stat: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percentile: Option<f64>,
    pub op: String,
    pub expected: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

fn default_assert_stat() -> String {
    "percentile".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityPropertyDef {
    pub id: String,
    pub kind: crate::variables::VarKind,
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_def: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityDef {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub properties: Vec<EntityPropertyDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityInstanceDef {
    pub id: String,
    pub def_id: String,
    #[serde(default)]
    pub values: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubsystemDef {
    pub id: String,
    pub scenario_id: String,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub outputs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectV2 {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub items: Vec<ItemV2>,
    #[serde(default)]
    pub categories: Vec<CategoryV2>,
    #[serde(default)]
    pub variables: Vec<VariableDef>,
    #[serde(default)]
    pub curves: Vec<CurveDef>,
    #[serde(default)]
    pub sources: Vec<SourceDef>,
    #[serde(default)]
    pub profiles: Vec<ProfileDef>,
    #[serde(default)]
    pub scenarios: Vec<ScenarioDef>,
    #[serde(default)]
    pub assertions: Vec<PresetAssertion>,
    #[serde(default)]
    pub entity_defs: Vec<EntityDef>,
    #[serde(default)]
    pub entity_instances: Vec<EntityInstanceDef>,
    #[serde(default)]
    pub subsystems: Vec<SubsystemDef>,
    #[serde(default)]
    pub unit_defs: Vec<crate::variables::UnitDef>,
}

pub const SCHEMA_VERSION_V2: u32 = 2;

pub fn entity_runtime(
    defs: &[EntityDef],
    instances: &[EntityInstanceDef],
) -> crate::variables::EntityRuntime {
    let mut runtime_defs: HashMap<String, crate::variables::EntityPropertyRuntime> = HashMap::new();
    for def in defs {
        runtime_defs.insert(
            def.id.clone(),
            def.properties
                .iter()
                .map(|prop| {
                    (
                        prop.id.clone(),
                        prop.kind,
                        prop.default.clone(),
                        prop.ref_def.clone(),
                    )
                })
                .collect(),
        );
    }
    let mut runtime_instances: HashMap<
        String,
        Vec<(String, crate::variables::EntityInstanceValues)>,
    > = HashMap::new();
    for def in defs {
        runtime_instances.insert(def.id.clone(), Vec::new());
    }
    for instance in instances {
        let Some(def) = defs.iter().find(|d| d.id == instance.def_id) else {
            continue;
        };
        let mut values: HashMap<String, Value> = def
            .properties
            .iter()
            .map(|prop| (prop.id.clone(), prop.default.clone()))
            .collect();
        for (key, value) in &instance.values {
            values.insert(key.clone(), value.clone());
        }
        runtime_instances
            .entry(instance.def_id.clone())
            .or_default()
            .push((instance.id.clone(), values));
    }
    crate::variables::EntityRuntime::new(runtime_defs, runtime_instances)
}

pub fn evaluate_item_property(
    item: &ItemV2,
    key: &str,
    ctx: &crate::variables::EvalContext,
) -> crate::formula::FormulaResult<Value> {
    match item.properties.get(key) {
        Some(ItemPropertyValue::Literal { literal }) => Ok(literal.clone()),
        Some(ItemPropertyValue::Formula { formula }) => ctx.eval(formula),
        None => Err(crate::formula::FormulaError::UnknownName(format!(
            "{key} (no such property on item {})",
            item.id
        ))),
    }
}

pub fn curves_map(defs: &[CurveDef]) -> Result<HashMap<String, Curve>> {
    let mut map: HashMap<String, Curve> = HashMap::new();
    for (i, def) in defs.iter().enumerate() {
        if !crate::variables::is_valid_identifier(&def.id) {
            return Err(CoreError::Validation(format!(
                "project.curves[{i}].id: curve id {} is not a valid identifier",
                def.id
            )));
        }
        if def.points.is_empty() {
            return Err(CoreError::Validation(format!(
                "project.curves[{i}].points: curve {} has no points",
                def.id
            )));
        }
        for window in def.points.windows(2) {
            if window[1].x <= window[0].x {
                return Err(CoreError::Validation(format!(
                    "project.curves[{i}].points: curve {} points must have strictly increasing x",
                    def.id
                )));
            }
        }
        let curve = Curve {
            points: def.points.iter().map(|p| (p.x, p.y)).collect(),
            interpolation: def.interpolation,
        };
        if map.insert(def.id.clone(), curve).is_some() {
            return Err(CoreError::Validation(format!(
                "project.curves[{i}].id: duplicate curve id {}",
                def.id
            )));
        }
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::variables::EvalContext;

    #[test]
    fn curves_map_builds_evaluable_curves() {
        let defs = vec![CurveDef {
            id: "xp_curve".to_string(),
            points: vec![
                CurvePoint { x: 1.0, y: 0.0 },
                CurvePoint { x: 5.0, y: 100.0 },
                CurvePoint { x: 10.0, y: 300.0 },
            ],
            interpolation: Interpolation::Linear,
        }];
        let curves = curves_map(&defs).unwrap();
        let ctx = EvalContext::new(vec![], HashMap::new(), curves);
        assert_eq!(ctx.eval("xp_curve(3)").unwrap(), Value::Num(50.0));
        assert_eq!(ctx.eval("xp_curve(99)").unwrap(), Value::Num(300.0));
    }

    #[test]
    fn item_property_formulas_evaluate() {
        use crate::variables::{EvalContext, VarKind, VariableDef};
        let item = ItemV2 {
            id: "sword".to_string(),
            name: "Sword".to_string(),
            category_id: None,
            properties: [
                (
                    "sell_value".to_string(),
                    ItemPropertyValue::Formula {
                        formula: "round(base_price * rarity_multiplier)".to_string(),
                    },
                ),
                (
                    "rarity".to_string(),
                    ItemPropertyValue::Literal {
                        literal: Value::Choice("rare".to_string()),
                    },
                ),
            ]
            .into_iter()
            .collect(),
        };
        let ctx = EvalContext::new(
            vec![
                VariableDef::input("base_price", VarKind::Number, Value::Num(250.0)),
                VariableDef::input("rarity_multiplier", VarKind::Number, Value::Num(1.5)),
            ],
            HashMap::new(),
            HashMap::new(),
        );
        assert_eq!(
            evaluate_item_property(&item, "sell_value", &ctx).unwrap(),
            Value::Num(375.0)
        );
        assert_eq!(
            evaluate_item_property(&item, "rarity", &ctx).unwrap(),
            Value::Choice("rare".to_string())
        );
        assert!(evaluate_item_property(&item, "missing", &ctx).is_err());
    }

    #[test]
    fn curves_map_rejects_duplicate_x_and_ids() {
        let bad_x = vec![CurveDef {
            id: "c".to_string(),
            points: vec![CurvePoint { x: 1.0, y: 0.0 }, CurvePoint { x: 1.0, y: 5.0 }],
            interpolation: Interpolation::Step,
        }];
        assert!(curves_map(&bad_x).is_err());
        let def = CurveDef {
            id: "c".to_string(),
            points: vec![CurvePoint { x: 1.0, y: 0.0 }],
            interpolation: Interpolation::Step,
        };
        assert!(curves_map(&[def.clone(), def]).is_err());
        let err = curves_map(&bad_x).unwrap_err().to_string();
        assert!(
            err.contains("project.curves[0]"),
            "error names the path: {err}"
        );
    }
}
