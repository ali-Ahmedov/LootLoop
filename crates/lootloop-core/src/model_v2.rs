use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::formula::{Interpolation, Value};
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
    #[serde(default)]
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
