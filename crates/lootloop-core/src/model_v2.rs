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
}

pub const SCHEMA_VERSION_V2: u32 = 2;

pub fn curves_map(defs: &[CurveDef]) -> Result<HashMap<String, Curve>> {
    let mut map: HashMap<String, Curve> = HashMap::new();
    for def in defs {
        if !crate::variables::is_valid_identifier(&def.id) {
            return Err(CoreError::Validation(format!(
                "curve id {} is not a valid identifier",
                def.id
            )));
        }
        if def.points.is_empty() {
            return Err(CoreError::Validation(format!(
                "curve {} has no points",
                def.id
            )));
        }
        for window in def.points.windows(2) {
            if window[1].x <= window[0].x {
                return Err(CoreError::Validation(format!(
                    "curve {} points must have strictly increasing x",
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
                "duplicate curve id {}",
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
    }
}
