use crate::error::{CoreError, Result};
use crate::mechanic::MechanicCapabilities;
use crate::model::{Outcome, QuantityRange, RewardTable, SelectionConfig};

pub trait RandomSource {
    fn next_unit(&mut self) -> f64;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub outcome_id: String,
    pub item_id: String,
    pub quantity: u32,
}

pub fn capabilities_for(config: &SelectionConfig) -> MechanicCapabilities {
    match config {
        SelectionConfig::WeightedSingle
        | SelectionConfig::IndependentRolls
        | SelectionConfig::MultipleWeighted { .. } => MechanicCapabilities {
            exact_probability: true,
            expected_quantity: true,
            simulation: true,
        },
    }
}

fn enabled_outcomes(table: &RewardTable) -> Vec<&Outcome> {
    table.outcomes.iter().filter(|o| o.enabled).collect()
}

fn roll_quantity(range: &QuantityRange, rng: &mut dyn RandomSource) -> Result<u32> {
    if range.min == 0 || range.min > range.max {
        return Err(CoreError::Validation(format!(
            "invalid quantity range {}..={}",
            range.min, range.max
        )));
    }
    let unit = rng.next_unit();
    if !unit.is_finite() {
        return Err(CoreError::Internal(
            "random source produced a non-finite unit value".to_string(),
        ));
    }
    let span = (range.max - range.min + 1) as f64;
    let rolled = range.min + (unit * span).floor() as u32;
    Ok(rolled.min(range.max))
}

fn weighted_pick<'a>(pool: &[&'a Outcome], rng: &mut dyn RandomSource) -> Result<&'a Outcome> {
    let mut total = 0.0f64;
    for outcome in pool {
        if !outcome.weight.is_finite() || outcome.weight < 0.0 {
            return Err(CoreError::Validation(format!(
                "invalid weight for outcome {}: {}",
                outcome.id, outcome.weight
            )));
        }
        total += outcome.weight;
    }
    if !total.is_finite() || total <= 0.0 {
        return Err(CoreError::Validation(
            "weighted selection requires positive total weight".to_string(),
        ));
    }
    let unit = rng.next_unit();
    if !unit.is_finite() {
        return Err(CoreError::Internal(
            "random source produced a non-finite unit value".to_string(),
        ));
    }
    let target = unit * total;
    let mut cumulative = 0.0f64;
    for outcome in pool {
        cumulative += outcome.weight;
        if target < cumulative {
            return Ok(outcome);
        }
    }
    pool.iter()
        .rev()
        .find(|o| o.weight > 0.0)
        .copied()
        .ok_or_else(|| CoreError::Validation("no selectable outcome".to_string()))
}

fn grant(outcome: &Outcome, rng: &mut dyn RandomSource) -> Result<Grant> {
    Ok(Grant {
        outcome_id: outcome.id.clone(),
        item_id: outcome.item_id.clone(),
        quantity: roll_quantity(&outcome.quantity, rng)?,
    })
}

pub fn attempt(table: &RewardTable, rng: &mut dyn RandomSource) -> Result<Vec<Grant>> {
    let enabled = enabled_outcomes(table);
    match &table.selection {
        SelectionConfig::WeightedSingle => Ok(vec![grant(weighted_pick(&enabled, rng)?, rng)?]),
        SelectionConfig::IndependentRolls => {
            let mut grants = Vec::new();
            for outcome in &enabled {
                let probability = outcome.probability.ok_or_else(|| {
                    CoreError::Validation(format!(
                        "missing independent-roll probability for outcome {}",
                        outcome.id
                    ))
                })?;
                if !probability.is_finite() || !(0.0..=1.0).contains(&probability) {
                    return Err(CoreError::Validation(format!(
                        "invalid probability for outcome {}: {}",
                        outcome.id, probability
                    )));
                }
                if rng.next_unit() < probability {
                    grants.push(grant(outcome, rng)?);
                }
            }
            Ok(grants)
        }
        SelectionConfig::MultipleWeighted { draws, replacement } => {
            let count = roll_quantity(draws, rng)?;
            if *replacement {
                let mut grants = Vec::new();
                for _ in 0..count {
                    grants.push(grant(weighted_pick(&enabled, rng)?, rng)?);
                }
                Ok(grants)
            } else {
                let mut pool: Vec<&Outcome> =
                    enabled.iter().copied().filter(|o| o.weight > 0.0).collect();
                if count as usize > pool.len() {
                    return Err(CoreError::Validation(format!(
                        "draws {count} exceed distinct selectable outcomes {}",
                        pool.len()
                    )));
                }
                let mut grants = Vec::new();
                for _ in 0..count {
                    let picked = weighted_pick(&pool, rng)?;
                    let picked_id = picked.id.clone();
                    grants.push(grant(picked, rng)?);
                    pool.retain(|o| o.id != picked_id);
                }
                Ok(grants)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RewardTable;
    use std::collections::VecDeque;

    struct StubRng {
        values: VecDeque<f64>,
    }

    impl StubRng {
        fn new(values: &[f64]) -> Self {
            Self {
                values: values.iter().copied().collect(),
            }
        }
    }

    impl RandomSource for StubRng {
        fn next_unit(&mut self) -> f64 {
            self.values.pop_front().expect("stub rng exhausted")
        }
    }

    fn outcome(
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

    fn table(selection: SelectionConfig, outcomes: Vec<Outcome>) -> RewardTable {
        RewardTable {
            id: "t".to_string(),
            name: "T".to_string(),
            selection,
            outcomes,
        }
    }

    #[test]
    fn weighted_single_picks_by_cumulative_boundary() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 3.0, None, 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.24, 0.0]);
        assert_eq!(attempt(&t, &mut rng).unwrap()[0].outcome_id, "a");
        let mut rng = StubRng::new(&[0.26, 0.0]);
        assert_eq!(attempt(&t, &mut rng).unwrap()[0].outcome_id, "b");
    }

    #[test]
    fn weighted_single_never_picks_zero_weight() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 0.0, None, 1, 1, true),
                outcome("b", 1.0, None, 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.999, 0.0]);
        assert_eq!(attempt(&t, &mut rng).unwrap()[0].outcome_id, "b");
    }

    #[test]
    fn weighted_single_rejects_zero_total_weight() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 0.0, None, 1, 1, true),
                outcome("b", 0.0, None, 1, 1, false),
            ],
        );
        let mut rng = StubRng::new(&[0.5]);
        assert!(matches!(
            attempt(&t, &mut rng),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn quantity_roll_includes_both_endpoints() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, None, 2, 5, true)],
        );
        let mut rng = StubRng::new(&[0.0, 0.0]);
        assert_eq!(attempt(&t, &mut rng).unwrap()[0].quantity, 2);
        let mut rng = StubRng::new(&[0.0, 0.999]);
        assert_eq!(attempt(&t, &mut rng).unwrap()[0].quantity, 5);
    }

    #[test]
    fn independent_rolls_grant_only_on_success() {
        let t = table(
            SelectionConfig::IndependentRolls,
            vec![
                outcome("a", 0.0, Some(0.5), 1, 1, true),
                outcome("b", 0.0, Some(0.25), 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.4, 0.0, 0.3]);
        let grants = attempt(&t, &mut rng).unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].outcome_id, "a");
    }

    #[test]
    fn independent_rolls_require_valid_probability() {
        let missing = table(
            SelectionConfig::IndependentRolls,
            vec![outcome("a", 0.0, None, 1, 1, true)],
        );
        let mut rng = StubRng::new(&[0.1]);
        assert!(attempt(&missing, &mut rng).is_err());
        let too_big = table(
            SelectionConfig::IndependentRolls,
            vec![outcome("a", 0.0, Some(1.5), 1, 1, true)],
        );
        let mut rng = StubRng::new(&[0.1]);
        assert!(attempt(&too_big, &mut rng).is_err());
    }

    #[test]
    fn multiple_with_replacement_allows_duplicates() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: true,
            },
            vec![outcome("a", 1.0, None, 1, 1, true)],
        );
        let mut rng = StubRng::new(&[0.0, 0.1, 0.0, 0.9, 0.0]);
        let grants = attempt(&t, &mut rng).unwrap();
        assert_eq!(grants.len(), 2);
        assert!(grants.iter().all(|g| g.outcome_id == "a"));
    }

    #[test]
    fn multiple_without_replacement_picks_distinct_outcomes() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 1.0, None, 1, 1, true),
                outcome("c", 1.0, None, 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.0, 0.0, 0.0, 0.99, 0.0]);
        let grants = attempt(&t, &mut rng).unwrap();
        assert_eq!(grants.len(), 2);
        assert_ne!(grants[0].outcome_id, grants[1].outcome_id);
    }

    #[test]
    fn multiple_without_replacement_rejects_excess_draws() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 3, max: 3 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 1.0, None, 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.0]);
        assert!(matches!(
            attempt(&t, &mut rng),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn invalid_quantity_range_is_rejected() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, None, 0, 2, true)],
        );
        let mut rng = StubRng::new(&[0.0, 0.0]);
        assert!(attempt(&t, &mut rng).is_err());
    }

    #[test]
    fn capabilities_cover_all_current_mechanics() {
        for config in [
            SelectionConfig::WeightedSingle,
            SelectionConfig::IndependentRolls,
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 1 },
                replacement: true,
            },
        ] {
            let caps = capabilities_for(&config);
            assert!(caps.exact_probability && caps.expected_quantity && caps.simulation);
        }
    }
}
