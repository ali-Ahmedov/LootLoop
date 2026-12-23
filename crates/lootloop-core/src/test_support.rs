use crate::model::{Outcome, QuantityRange, RewardTable, SelectionConfig};

pub(crate) fn outcome(
    id: &str,
    weight: f64,
    probability: Option<f64>,
    min: u32,
    max: u32,
    enabled: bool,
) -> Outcome {
    Outcome {
        id: id.to_string(),
        item_id: format!("item-{id}"),
        weight,
        probability,
        quantity: QuantityRange { min, max },
        enabled,
    }
}

pub(crate) fn table(selection: SelectionConfig, outcomes: Vec<Outcome>) -> RewardTable {
    RewardTable {
        id: "t".to_string(),
        name: "T".to_string(),
        selection,
        outcomes,
    }
}
