use crate::error::{CoreError, Result};
use crate::model::RewardTable;
use crate::rng::SeededRng;
use crate::selection::{attempt, validate_attempt_inputs};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationRequest {
    pub seed: u64,
    pub iterations: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeStats {
    pub outcome_id: String,
    pub item_id: String,
    pub attempts_with_grant: u64,
    pub total_quantity: u64,
    pub probability: f64,
    pub expected_quantity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemStats {
    pub item_id: String,
    pub attempts_with_grant: u64,
    pub total_quantity: u64,
    pub probability: f64,
    pub expected_quantity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationResult {
    pub seed: u64,
    pub iterations: u32,
    pub total_grants: u64,
    pub outcomes: Vec<OutcomeStats>,
    pub items: Vec<ItemStats>,
}

pub fn simulate(table: &RewardTable, request: &SimulationRequest) -> Result<SimulationResult> {
    if request.iterations == 0 {
        return Err(CoreError::Validation(
            "simulation iterations must be at least 1".to_string(),
        ));
    }
    validate_attempt_inputs(table)?;

    let mut outcome_attempts: HashMap<String, u64> = HashMap::new();
    let mut outcome_quantities: HashMap<String, u64> = HashMap::new();
    let mut item_order: Vec<String> = Vec::new();
    for outcome in &table.outcomes {
        if !item_order.contains(&outcome.item_id) {
            item_order.push(outcome.item_id.clone());
        }
    }
    let mut item_attempts: HashMap<String, u64> = HashMap::new();
    let mut item_quantities: HashMap<String, u64> = HashMap::new();
    let mut total_grants: u64 = 0;

    let mut rng = SeededRng::new(request.seed);
    for _ in 0..request.iterations {
        let grants = attempt(table, &mut rng)?;
        total_grants += grants.len() as u64;
        let mut seen_outcomes: HashSet<String> = HashSet::new();
        let mut seen_items: HashSet<String> = HashSet::new();
        for grant in &grants {
            *outcome_quantities
                .entry(grant.outcome_id.clone())
                .or_insert(0) += grant.quantity as u64;
            seen_outcomes.insert(grant.outcome_id.clone());
            *item_quantities.entry(grant.item_id.clone()).or_insert(0) += grant.quantity as u64;
            seen_items.insert(grant.item_id.clone());
        }
        for outcome_id in &seen_outcomes {
            *outcome_attempts.entry(outcome_id.clone()).or_insert(0) += 1;
        }
        for item_id in &seen_items {
            *item_attempts.entry(item_id.clone()).or_insert(0) += 1;
        }
    }

    let iterations = request.iterations as f64;
    let outcomes = table
        .outcomes
        .iter()
        .map(|outcome| {
            let attempts_with = outcome_attempts
                .get(outcome.id.as_str())
                .copied()
                .unwrap_or(0);
            let quantity = outcome_quantities
                .get(outcome.id.as_str())
                .copied()
                .unwrap_or(0);
            OutcomeStats {
                outcome_id: outcome.id.clone(),
                item_id: outcome.item_id.clone(),
                attempts_with_grant: attempts_with,
                total_quantity: quantity,
                probability: attempts_with as f64 / iterations,
                expected_quantity: quantity as f64 / iterations,
            }
        })
        .collect();
    let items = item_order
        .iter()
        .map(|item_id| {
            let attempts_with = item_attempts.get(item_id.as_str()).copied().unwrap_or(0);
            let quantity = item_quantities.get(item_id.as_str()).copied().unwrap_or(0);
            ItemStats {
                item_id: item_id.to_string(),
                attempts_with_grant: attempts_with,
                total_quantity: quantity,
                probability: attempts_with as f64 / iterations,
                expected_quantity: quantity as f64 / iterations,
            }
        })
        .collect();

    Ok(SimulationResult {
        seed: request.seed,
        iterations: request.iterations,
        total_grants,
        outcomes,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SelectionConfig;
    use crate::test_support::{outcome, table};

    fn weighted_table() -> RewardTable {
        table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 3.0, None, 1, 1, true),
            ],
        )
    }

    #[test]
    fn same_seed_reproduces_identical_result() {
        let t = weighted_table();
        let req = SimulationRequest {
            seed: 99,
            iterations: 200,
        };
        assert_eq!(simulate(&t, &req).unwrap(), simulate(&t, &req).unwrap());
    }

    #[test]
    fn different_seeds_produce_different_results() {
        let t = weighted_table();
        let a = simulate(
            &t,
            &SimulationRequest {
                seed: 1,
                iterations: 200,
            },
        )
        .unwrap();
        let b = simulate(
            &t,
            &SimulationRequest {
                seed: 2,
                iterations: 200,
            },
        )
        .unwrap();
        assert_ne!(a, b);
        assert_eq!(a.seed, 1);
        assert_eq!(a.iterations, 200);
    }

    #[test]
    fn zero_iterations_are_rejected() {
        let t = weighted_table();
        let req = SimulationRequest {
            seed: 1,
            iterations: 0,
        };
        assert!(matches!(simulate(&t, &req), Err(CoreError::Validation(_))));
    }

    #[test]
    fn weighted_frequency_tracks_weights() {
        let t = weighted_table();
        let result = simulate(
            &t,
            &SimulationRequest {
                seed: 99,
                iterations: 4000,
            },
        )
        .unwrap();
        let b = result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "b")
            .unwrap();
        assert!((0.72..=0.78).contains(&b.probability), "{}", b.probability);
        assert_eq!(result.total_grants, 4000);
        assert_eq!(result.seed, 99);
        assert_eq!(result.iterations, 4000);
    }

    #[test]
    fn independent_certain_grant_aggregates_exactly() {
        let t = table(
            SelectionConfig::IndependentRolls,
            vec![outcome("a", 0.0, Some(1.0), 2, 2, true)],
        );
        let result = simulate(
            &t,
            &SimulationRequest {
                seed: 5,
                iterations: 100,
            },
        )
        .unwrap();
        assert_eq!(result.outcomes[0].attempts_with_grant, 100);
        assert_eq!(result.outcomes[0].total_quantity, 200);
        assert_eq!(result.outcomes[0].probability, 1.0);
        assert_eq!(result.outcomes[0].expected_quantity, 2.0);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].total_quantity, 200);
        assert_eq!(result.total_grants, 100);
    }

    #[test]
    fn disabled_outcomes_and_items_report_zero() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 3.0, None, 1, 1, false),
            ],
        );
        let result = simulate(
            &t,
            &SimulationRequest {
                seed: 3,
                iterations: 50,
            },
        )
        .unwrap();
        let b = result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "b")
            .unwrap();
        assert_eq!(b.attempts_with_grant, 0);
        assert_eq!(b.total_quantity, 0);
        assert_eq!(result.items.len(), 2);
        let item_b = result.items.iter().find(|i| i.item_id == "item-b").unwrap();
        assert_eq!(item_b.probability, 0.0);
    }

    #[test]
    fn invalid_table_is_rejected_before_simulation() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, Some(0.5), 1, 1, true)],
        );
        let req = SimulationRequest {
            seed: 1,
            iterations: 10,
        };
        assert!(matches!(simulate(&t, &req), Err(CoreError::Validation(_))));
    }
}
