use std::collections::HashSet;

use crate::error::{CoreError, Result};
use crate::mechanic::{Mechanic, MechanicCapabilities};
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
            exact_probability: false,
            expected_quantity: false,
            simulation: true,
        },
    }
}

impl Mechanic for SelectionConfig {
    fn id(&self) -> &str {
        match self {
            SelectionConfig::WeightedSingle => "weighted_single",
            SelectionConfig::IndependentRolls => "independent_rolls",
            SelectionConfig::MultipleWeighted { .. } => "multiple_weighted",
        }
    }

    fn capabilities(&self) -> MechanicCapabilities {
        capabilities_for(self)
    }
}

fn enabled_outcomes(table: &RewardTable) -> Vec<&Outcome> {
    table.outcomes.iter().filter(|o| o.enabled).collect()
}

fn next_unit_checked(rng: &mut dyn RandomSource) -> Result<f64> {
    let unit = rng.next_unit();
    if !unit.is_finite() || !(0.0..1.0).contains(&unit) {
        return Err(CoreError::Internal(format!(
            "random source produced out-of-range unit value: {unit}"
        )));
    }
    Ok(unit)
}

fn validate_quantity_range(range: &QuantityRange) -> Result<()> {
    match crate::validation::quantity_range_error(range) {
        Some(message) => Err(CoreError::Validation(message)),
        None => Ok(()),
    }
}

fn roll_quantity(range: &QuantityRange, rng: &mut dyn RandomSource) -> Result<u32> {
    validate_quantity_range(range)?;
    let unit = next_unit_checked(rng)?;
    let span = (range.max - range.min + 1) as f64;
    let rolled = range.min + (unit * span).floor() as u32;
    Ok(rolled.min(range.max))
}

fn weighted_pick_idx(pool: &[&Outcome], rng: &mut dyn RandomSource) -> Result<usize> {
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
    let unit = next_unit_checked(rng)?;
    let target = unit * total;
    let mut cumulative = 0.0f64;
    for (index, outcome) in pool.iter().enumerate() {
        cumulative += outcome.weight;
        if target < cumulative {
            return Ok(index);
        }
    }
    pool.iter()
        .rposition(|o| o.weight > 0.0)
        .ok_or_else(|| CoreError::Validation("no selectable outcome".to_string()))
}

fn weighted_pick<'a>(pool: &[&'a Outcome], rng: &mut dyn RandomSource) -> Result<&'a Outcome> {
    Ok(pool[weighted_pick_idx(pool, rng)?])
}

fn validate_attempt_inputs(table: &RewardTable) -> Result<()> {
    let independent = matches!(table.selection, SelectionConfig::IndependentRolls);
    let mut seen_ids: HashSet<&str> = HashSet::new();
    for outcome in &table.outcomes {
        if outcome.id.trim().is_empty() {
            return Err(CoreError::Validation(
                "outcome id must not be empty".to_string(),
            ));
        }
        if !seen_ids.insert(outcome.id.as_str()) {
            return Err(CoreError::Validation(format!(
                "duplicate outcome id: {}",
                outcome.id
            )));
        }
        validate_quantity_range(&outcome.quantity)?;
        if !outcome.weight.is_finite() || outcome.weight < 0.0 {
            return Err(CoreError::Validation(format!(
                "invalid weight for outcome {}: {}",
                outcome.id, outcome.weight
            )));
        }
        match (independent, outcome.probability) {
            (true, None) => {
                return Err(CoreError::Validation(format!(
                    "missing independent-roll probability for outcome {}",
                    outcome.id
                )));
            }
            (true, Some(p)) if !p.is_finite() || !(0.0..=1.0).contains(&p) => {
                return Err(CoreError::Validation(format!(
                    "invalid probability for outcome {}: {}",
                    outcome.id, p
                )));
            }
            (false, Some(_)) => {
                return Err(CoreError::Validation(format!(
                    "unexpected probability for outcome {} under weighted mechanic",
                    outcome.id
                )));
            }
            _ => {}
        }
    }
    match &table.selection {
        SelectionConfig::IndependentRolls => Ok(()),
        SelectionConfig::WeightedSingle => {
            let total: f64 = table
                .outcomes
                .iter()
                .filter(|o| o.enabled)
                .map(|o| o.weight)
                .sum();
            if !total.is_finite() || total <= 0.0 {
                return Err(CoreError::Validation(
                    "weighted selection requires positive total weight".to_string(),
                ));
            }
            Ok(())
        }
        SelectionConfig::MultipleWeighted { draws, replacement } => {
            validate_quantity_range(draws)?;
            let total: f64 = table
                .outcomes
                .iter()
                .filter(|o| o.enabled)
                .map(|o| o.weight)
                .sum();
            if !total.is_finite() || total <= 0.0 {
                return Err(CoreError::Validation(
                    "weighted selection requires positive total weight".to_string(),
                ));
            }
            if !replacement {
                let distinct = table
                    .outcomes
                    .iter()
                    .filter(|o| o.enabled && o.weight > 0.0)
                    .count();
                if draws.max as usize > distinct {
                    return Err(CoreError::Validation(format!(
                        "draws.max {} exceeds distinct selectable outcomes {distinct}",
                        draws.max
                    )));
                }
            }
            Ok(())
        }
    }
}

fn grant(outcome: &Outcome, rng: &mut dyn RandomSource) -> Result<Grant> {
    Ok(Grant {
        outcome_id: outcome.id.clone(),
        item_id: outcome.item_id.clone(),
        quantity: roll_quantity(&outcome.quantity, rng)?,
    })
}

pub fn attempt(table: &RewardTable, rng: &mut dyn RandomSource) -> Result<Vec<Grant>> {
    validate_attempt_inputs(table)?;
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
                if next_unit_checked(rng)? < probability {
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
                let mut grants = Vec::new();
                for _ in 0..count {
                    let index = weighted_pick_idx(&pool, rng)?;
                    let picked = pool[index];
                    grants.push(grant(picked, rng)?);
                    pool.remove(index);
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
    fn out_of_range_unit_draw_is_internal_error() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, None, 1, 1, true)],
        );
        for unit in [1.0, 1.5, -0.1] {
            let mut rng = StubRng::new(&[unit]);
            assert!(matches!(attempt(&t, &mut rng), Err(CoreError::Internal(_))));
        }
    }

    #[test]
    fn empty_outcomes_are_rejected() {
        let t = table(SelectionConfig::WeightedSingle, vec![]);
        let mut rng = StubRng::new(&[]);
        assert!(matches!(
            attempt(&t, &mut rng),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn inverted_quantity_range_is_rejected() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, None, 3, 1, true)],
        );
        let mut rng = StubRng::new(&[0.0, 0.0]);
        assert!(attempt(&t, &mut rng).is_err());
    }

    #[test]
    fn duplicate_outcome_ids_are_rejected() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 1.0, None, 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.0, 0.0, 0.0, 0.99, 0.0]);
        assert!(matches!(
            attempt(&t, &mut rng),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn cumulative_boundary_selects_next_outcome() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 3.0, None, 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.25, 0.0]);
        assert_eq!(attempt(&t, &mut rng).unwrap()[0].outcome_id, "b");
    }

    #[test]
    fn independent_probability_endpoints() {
        let t = table(
            SelectionConfig::IndependentRolls,
            vec![
                outcome("never", 0.0, Some(0.0), 1, 1, true),
                outcome("always", 0.0, Some(1.0), 1, 1, true),
            ],
        );
        let mut rng = StubRng::new(&[0.0, 0.999, 0.0]);
        let grants = attempt(&t, &mut rng).unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].outcome_id, "always");
    }

    #[test]
    fn probability_forbidden_under_weighted_mechanic() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, Some(0.5), 1, 1, true)],
        );
        let mut rng = StubRng::new(&[]);
        assert!(matches!(
            attempt(&t, &mut rng),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn disabled_outcome_fields_still_validate() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 1.0, Some(0.5), 1, 1, false),
            ],
        );
        let mut rng = StubRng::new(&[0.0, 0.0]);
        assert!(attempt(&t, &mut rng).is_err());
    }

    #[test]
    fn draws_range_exceeding_distinct_outcomes_is_rejected_before_rolling() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 3 },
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
    fn capabilities_declare_simulation_only_until_exact_module() {
        for config in [
            SelectionConfig::WeightedSingle,
            SelectionConfig::IndependentRolls,
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 1 },
                replacement: true,
            },
        ] {
            let caps = capabilities_for(&config);
            assert!(!caps.exact_probability && !caps.expected_quantity && caps.simulation);
        }
        let mut registry = crate::mechanic::MechanicRegistry::new();
        registry
            .register(Box::new(SelectionConfig::WeightedSingle))
            .unwrap();
        let found = registry.find("weighted_single").expect("registered");
        assert_eq!(found.id(), "weighted_single");
        assert!(found.capabilities().simulation);
    }
}
