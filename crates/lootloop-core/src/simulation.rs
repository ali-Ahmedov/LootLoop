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
    pub observed_probability: f64,
    pub observed_expected_quantity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemStats {
    pub item_id: String,
    pub attempts_with_grant: u64,
    pub total_quantity: u64,
    pub observed_probability: f64,
    pub observed_expected_quantity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationResult {
    pub seed: u64,
    pub iterations: u32,
    pub total_grants: u64,
    pub outcomes: Vec<OutcomeStats>,
    pub items: Vec<ItemStats>,
}

fn rate(part: u64, total: f64) -> f64 {
    part as f64 / total
}

pub fn simulate_project(
    project: &crate::model::Project,
    source_id: &str,
    request: &SimulationRequest,
) -> Result<SimulationResult> {
    crate::validation::ensure_valid(project)?;
    let source = project
        .reward_sources
        .iter()
        .find(|s| s.id == source_id)
        .ok_or_else(|| CoreError::Validation(format!("unknown reward source id: {source_id}")))?;
    let table = project
        .reward_tables
        .iter()
        .find(|t| t.id == source.table_id)
        .ok_or_else(|| {
            CoreError::Validation(format!("unknown reward table id: {}", source.table_id))
        })?;
    simulate(table, request)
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
                observed_probability: rate(attempts_with, iterations),
                observed_expected_quantity: rate(quantity, iterations),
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
                observed_probability: rate(attempts_with, iterations),
                observed_expected_quantity: rate(quantity, iterations),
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
        assert!(
            (0.72..=0.78).contains(&b.observed_probability),
            "{}",
            b.observed_probability
        );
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
        assert_eq!(result.outcomes[0].observed_probability, 1.0);
        assert_eq!(result.outcomes[0].observed_expected_quantity, 2.0);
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
        assert_eq!(item_b.observed_probability, 0.0);
    }

    #[test]
    fn request_and_result_round_trip_through_json() {
        let t = weighted_table();
        let req = SimulationRequest {
            seed: 5,
            iterations: 25,
        };
        let req_back: SimulationRequest =
            serde_json::from_str(&serde_json::to_string(&req).unwrap()).unwrap();
        assert_eq!(req_back, req);
        let result = simulate(&t, &req).unwrap();
        let back: SimulationResult =
            serde_json::from_str(&serde_json::to_string(&result).unwrap()).unwrap();
        assert_eq!(back, result);
    }

    #[test]
    fn simulate_project_runs_full_validation_first() {
        use crate::model::{Project, RewardSource};
        let mut project = Project {
            id: "demo".to_string(),
            name: "Demo".to_string(),
            items: vec![
                crate::model::Item {
                    id: "item-a".to_string(),
                    name: "A".to_string(),
                    category_id: None,
                },
                crate::model::Item {
                    id: "item-b".to_string(),
                    name: "B".to_string(),
                    category_id: None,
                },
            ],
            categories: vec![],
            variables: vec![],
            reward_sources: vec![RewardSource {
                id: "src".to_string(),
                name: "Source".to_string(),
                table_id: "t".to_string(),
            }],
            reward_tables: vec![weighted_table()],
        };
        project.reward_tables[0].id = "t".to_string();
        let req = SimulationRequest {
            seed: 1,
            iterations: 10,
        };
        assert!(simulate_project(&project, "src", &req).is_ok());
        assert!(matches!(
            simulate_project(&project, "missing", &req),
            Err(CoreError::Validation(_))
        ));
        project.reward_tables[0].outcomes[0].item_id = "dangling".to_string();
        assert!(matches!(
            simulate_project(&project, "src", &req),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn empty_table_is_rejected() {
        let t = table(SelectionConfig::WeightedSingle, vec![]);
        let req = SimulationRequest {
            seed: 1,
            iterations: 10,
        };
        assert!(matches!(simulate(&t, &req), Err(CoreError::Validation(_))));
    }

    #[test]
    fn single_iteration_matches_direct_attempt_stream() {
        let t = weighted_table();
        let result = simulate(
            &t,
            &SimulationRequest {
                seed: 99,
                iterations: 1,
            },
        )
        .unwrap();
        let mut rng = SeededRng::new(99);
        let direct = crate::selection::attempt(&t, &mut rng).unwrap();
        assert_eq!(result.total_grants as usize, direct.len());
        assert_eq!(
            result.outcomes[0].total_quantity,
            direct
                .iter()
                .filter(|g| g.outcome_id == "a")
                .map(|g| g.quantity as u64)
                .sum::<u64>()
        );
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
