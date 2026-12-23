use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub items: Vec<Item>,
    pub categories: Vec<Category>,
    pub variables: Vec<Variable>,
    pub reward_sources: Vec<RewardSource>,
    pub reward_tables: Vec<RewardTable>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub id: String,
    pub name: String,
    pub value: VariableValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum VariableValue {
    Numeric(f64),
    Tag(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuantityRange {
    pub min: u32,
    pub max: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RewardSource {
    pub id: String,
    pub name: String,
    pub table_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RewardTable {
    pub id: String,
    pub name: String,
    pub selection: SelectionConfig,
    pub outcomes: Vec<Outcome>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub id: String,
    pub item_id: String,
    pub weight: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<f64>,
    pub quantity: QuantityRange,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mechanic", rename_all = "snake_case")]
pub enum SelectionConfig {
    WeightedSingle,
    IndependentRolls,
    MultipleWeighted {
        draws: QuantityRange,
        replacement: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_project() -> Project {
        Project {
            id: "demo".to_string(),
            name: "Demo Game".to_string(),
            items: vec![
                Item {
                    id: "sword".to_string(),
                    name: "Sword".to_string(),
                    category_id: Some("weapons".to_string()),
                },
                Item {
                    id: "potion".to_string(),
                    name: "Potion".to_string(),
                    category_id: None,
                },
            ],
            categories: vec![Category {
                id: "weapons".to_string(),
                name: "Weapons".to_string(),
            }],
            variables: vec![
                Variable {
                    id: "luck".to_string(),
                    name: "Luck".to_string(),
                    value: VariableValue::Numeric(1.5),
                },
                Variable {
                    id: "season".to_string(),
                    name: "Season".to_string(),
                    value: VariableValue::Tag("winter".to_string()),
                },
            ],
            reward_sources: vec![RewardSource {
                id: "boss".to_string(),
                name: "Boss".to_string(),
                table_id: "boss-table".to_string(),
            }],
            reward_tables: vec![RewardTable {
                id: "boss-table".to_string(),
                name: "Boss Table".to_string(),
                selection: SelectionConfig::MultipleWeighted {
                    draws: QuantityRange { min: 1, max: 1 },
                    replacement: false,
                },
                outcomes: vec![
                    Outcome {
                        id: "o1".to_string(),
                        item_id: "sword".to_string(),
                        weight: 1.0,
                        probability: None,
                        quantity: QuantityRange { min: 1, max: 1 },
                        enabled: true,
                    },
                    Outcome {
                        id: "o2".to_string(),
                        item_id: "potion".to_string(),
                        weight: 9.0,
                        probability: None,
                        quantity: QuantityRange { min: 1, max: 3 },
                        enabled: false,
                    },
                ],
            }],
        }
    }

    #[test]
    fn project_round_trips_through_json() {
        let project = sample_project();
        let json = serde_json::to_string(&project).unwrap();
        let back: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(back, project);
    }

    #[test]
    fn selection_config_wire_format_is_pinned() {
        let weighted = serde_json::to_string(&SelectionConfig::WeightedSingle).unwrap();
        assert_eq!(weighted, "{\"mechanic\":\"weighted_single\"}");
        let multiple = serde_json::to_string(&SelectionConfig::MultipleWeighted {
            draws: QuantityRange { min: 1, max: 3 },
            replacement: false,
        })
        .unwrap();
        assert_eq!(
            multiple,
            "{\"mechanic\":\"multiple_weighted\",\"draws\":{\"min\":1,\"max\":3},\"replacement\":false}"
        );
        let independent: SelectionConfig =
            serde_json::from_str("{\"mechanic\":\"independent_rolls\"}").unwrap();
        assert_eq!(independent, SelectionConfig::IndependentRolls);
    }

    #[test]
    fn project_missing_collection_field_is_rejected() {
        let parsed = serde_json::from_str::<Project>("{\"id\":\"x\",\"name\":\"X\"}");
        assert!(parsed.is_err());
    }

    #[test]
    fn outcome_defaults_enabled_and_optional_probability() {
        let outcome: Outcome = serde_json::from_str(
            "{\"id\":\"o\",\"item_id\":\"i\",\"weight\":1.0,\"quantity\":{\"min\":1,\"max\":2}}",
        )
        .unwrap();
        assert!(outcome.enabled);
        assert_eq!(outcome.probability, None);
    }
}
