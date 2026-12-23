use crate::error::{CoreError, Result};
use crate::model::{Outcome, QuantityRange, RewardTable, SelectionConfig};
use crate::selection::validate_attempt_inputs;
use std::collections::HashMap;

const MAX_EXACT_NON_TARGET_OUTCOMES: usize = 64;
const MAX_EXACT_DP_STATES: f64 = 200_000.0;

fn total_enabled_weight(table: &RewardTable) -> f64 {
    table
        .outcomes
        .iter()
        .filter(|o| o.enabled)
        .map(|o| o.weight)
        .sum()
}

fn quantity_expectation(range: &QuantityRange) -> f64 {
    (range.min as f64 + range.max as f64) / 2.0
}

fn find_outcome<'a>(table: &'a RewardTable, outcome_id: &str) -> Result<&'a Outcome> {
    table
        .outcomes
        .iter()
        .find(|o| o.id == outcome_id)
        .ok_or_else(|| CoreError::Validation(format!("unknown outcome id: {outcome_id}")))
}

fn mean_at_least_one(draw_probability: f64, draws: &QuantityRange) -> f64 {
    if draw_probability <= 0.0 {
        return 0.0;
    }
    if draw_probability >= 1.0 {
        return 1.0;
    }
    let no_event_probability = 1.0 - draw_probability;
    let terms = (draws.max - draws.min + 1) as f64;
    let sum = no_event_probability.powf(draws.min as f64)
        * (1.0 - no_event_probability.powf(terms))
        / (1.0 - no_event_probability);
    1.0 - sum / terms
}

fn states_exceed_cap(n: usize, max_needed: usize) -> bool {
    let layers = max_needed.saturating_sub(1).min(n);
    let mut term = 1.0f64;
    let mut sum = 1.0f64;
    for i in 1..=layers {
        term *= (n - i + 1) as f64 / i as f64;
        sum += term;
        if sum > MAX_EXACT_DP_STATES {
            return true;
        }
    }
    false
}

fn inclusion_no_replacement(
    target_weight: f64,
    other_weights: &[f64],
    draws: &QuantityRange,
) -> Result<f64> {
    if target_weight <= 0.0 {
        return Ok(0.0);
    }
    if other_weights.len() > MAX_EXACT_NON_TARGET_OUTCOMES {
        return Err(CoreError::Unsupported(format!(
            "exact no-replacement inclusion unsupported for more than {MAX_EXACT_NON_TARGET_OUTCOMES} non-target outcomes"
        )));
    }
    let n = other_weights.len();
    let max_needed = (draws.max as usize).min(n + 1);
    if states_exceed_cap(n, max_needed) {
        return Err(CoreError::Unsupported(
            "exact no-replacement inclusion exceeds the DP state cap for this table and draws range"
                .to_string(),
        ));
    }
    let total_weight: f64 = target_weight + other_weights.iter().sum::<f64>();
    let mask_weight = |mask: u64| -> f64 {
        other_weights
            .iter()
            .enumerate()
            .filter(|(j, _)| (mask >> j) & 1 == 1)
            .map(|(_, w)| *w)
            .sum()
    };
    let mut dp: HashMap<u64, f64> = HashMap::new();
    dp.insert(0, 1.0);
    let mut within = vec![0.0f64; max_needed + 1];
    for layer in 0..max_needed {
        let entries: Vec<(u64, f64)> = dp
            .iter()
            .filter(|(mask, _)| mask.count_ones() as usize == layer)
            .map(|(mask, prob)| (*mask, *prob))
            .collect();
        for (mask, prob) in entries {
            let subset_sum = mask_weight(mask);
            within[layer + 1] += prob * target_weight / (total_weight - subset_sum);
            if layer + 1 < max_needed {
                for (j, weight) in other_weights.iter().enumerate() {
                    if (mask >> j) & 1 == 0 {
                        *dp.entry(mask | (1u64 << j)).or_insert(0.0) +=
                            prob * weight / (total_weight - subset_sum);
                    }
                }
            }
        }
    }
    for k in 1..=max_needed {
        within[k] += within[k - 1];
    }
    let inclusion_for_k = |k: usize| -> f64 {
        if k == 0 {
            0.0
        } else if k > n + 1 {
            1.0
        } else {
            within[k.min(max_needed)]
        }
    };
    let lo = draws.min as usize;
    let hi = draws.max as usize;
    let capped_hi = hi.min(n + 1);
    let mut sum = 0.0;
    if lo <= capped_hi {
        for k in lo..=capped_hi {
            sum += inclusion_for_k(k);
        }
    }
    if hi > capped_hi {
        let extra_start = lo.max(capped_hi + 1);
        if hi >= extra_start {
            sum += (hi - extra_start + 1) as f64;
        }
    }
    Ok(sum / (hi - lo + 1) as f64)
}

fn outcome_probability_inner(table: &RewardTable, outcome: &Outcome) -> Result<f64> {
    if !outcome.enabled {
        return Ok(0.0);
    }
    match &table.selection {
        SelectionConfig::WeightedSingle => Ok(outcome.weight / total_enabled_weight(table)),
        SelectionConfig::IndependentRolls => Ok(outcome.probability.unwrap_or(0.0)),
        SelectionConfig::MultipleWeighted { draws, replacement } => {
            if *replacement {
                Ok(mean_at_least_one(
                    outcome.weight / total_enabled_weight(table),
                    draws,
                ))
            } else {
                let others: Vec<f64> = table
                    .outcomes
                    .iter()
                    .filter(|o| o.enabled && o.weight > 0.0 && o.id != outcome.id)
                    .map(|o| o.weight)
                    .collect();
                inclusion_no_replacement(outcome.weight, &others, draws)
            }
        }
    }
}

fn expected_quantity_inner(table: &RewardTable, outcome: &Outcome) -> Result<f64> {
    if !outcome.enabled {
        return Ok(0.0);
    }
    let expected_qty = quantity_expectation(&outcome.quantity);
    match &table.selection {
        SelectionConfig::WeightedSingle => {
            Ok(outcome.weight / total_enabled_weight(table) * expected_qty)
        }
        SelectionConfig::IndependentRolls => Ok(outcome.probability.unwrap_or(0.0) * expected_qty),
        SelectionConfig::MultipleWeighted { draws, replacement } => {
            if *replacement {
                let expected_draws = quantity_expectation(draws);
                Ok(expected_draws * (outcome.weight / total_enabled_weight(table)) * expected_qty)
            } else {
                Ok(outcome_probability_inner(table, outcome)? * expected_qty)
            }
        }
    }
}

fn in_attempts(probability_per_attempt: f64, attempts: u64) -> f64 {
    if attempts == 0 {
        return 0.0;
    }
    (1.0 - (1.0 - probability_per_attempt).powf(attempts as f64)).clamp(0.0, 1.0)
}

pub fn outcome_probability(table: &RewardTable, outcome_id: &str) -> Result<f64> {
    validate_attempt_inputs(table)?;
    let outcome = find_outcome(table, outcome_id)?;
    outcome_probability_inner(table, outcome)
}

pub fn expected_outcome_quantity(table: &RewardTable, outcome_id: &str) -> Result<f64> {
    validate_attempt_inputs(table)?;
    let outcome = find_outcome(table, outcome_id)?;
    expected_quantity_inner(table, outcome)
}

pub fn probability_outcome_in_attempts(
    table: &RewardTable,
    outcome_id: &str,
    attempts: u64,
) -> Result<f64> {
    Ok(in_attempts(
        outcome_probability(table, outcome_id)?,
        attempts,
    ))
}

pub fn item_probability(table: &RewardTable, item_id: &str) -> Result<f64> {
    validate_attempt_inputs(table)?;
    if !table.outcomes.iter().any(|o| o.item_id == item_id) {
        return Err(CoreError::Validation(format!("unknown item id: {item_id}")));
    }
    let enabled: Vec<&Outcome> = table
        .outcomes
        .iter()
        .filter(|o| o.enabled && o.item_id == item_id)
        .collect();
    if enabled.is_empty() {
        return Ok(0.0);
    }
    let item_weight: f64 = enabled.iter().map(|o| o.weight).sum();
    match &table.selection {
        SelectionConfig::WeightedSingle => Ok(item_weight / total_enabled_weight(table)),
        SelectionConfig::IndependentRolls => {
            let none = enabled
                .iter()
                .map(|o| 1.0 - o.probability.unwrap_or(0.0))
                .product::<f64>();
            Ok(1.0 - none)
        }
        SelectionConfig::MultipleWeighted { draws, replacement } => {
            if *replacement {
                Ok(mean_at_least_one(
                    item_weight / total_enabled_weight(table),
                    draws,
                ))
            } else {
                let others: Vec<f64> = table
                    .outcomes
                    .iter()
                    .filter(|o| o.enabled && o.weight > 0.0 && o.item_id != item_id)
                    .map(|o| o.weight)
                    .collect();
                inclusion_no_replacement(item_weight, &others, draws)
            }
        }
    }
}

pub fn probability_item_in_attempts(
    table: &RewardTable,
    item_id: &str,
    attempts: u64,
) -> Result<f64> {
    Ok(in_attempts(item_probability(table, item_id)?, attempts))
}

pub fn expected_outcome_quantity_in_attempts(
    table: &RewardTable,
    outcome_id: &str,
    attempts: u64,
) -> Result<f64> {
    Ok(expected_outcome_quantity(table, outcome_id)? * attempts as f64)
}

pub fn expected_item_quantity_in_attempts(
    table: &RewardTable,
    item_id: &str,
    attempts: u64,
) -> Result<f64> {
    Ok(expected_item_quantity(table, item_id)? * attempts as f64)
}

pub fn expected_item_quantity(table: &RewardTable, item_id: &str) -> Result<f64> {
    validate_attempt_inputs(table)?;
    if !table.outcomes.iter().any(|o| o.item_id == item_id) {
        return Err(CoreError::Validation(format!("unknown item id: {item_id}")));
    }
    let mut total = 0.0;
    for outcome in table
        .outcomes
        .iter()
        .filter(|o| o.enabled && o.item_id == item_id)
    {
        total += expected_quantity_inner(table, outcome)?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{outcome, table};

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-12,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn weighted_single_exact_values() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 2, 4, true),
                outcome("b", 3.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&t, "a").unwrap(), 0.25);
        close(expected_outcome_quantity(&t, "a").unwrap(), 0.75);
        close(expected_outcome_quantity(&t, "b").unwrap(), 0.75);
    }

    #[test]
    fn independent_anchor_five_percent_twenty_attempts() {
        let t = table(
            SelectionConfig::IndependentRolls,
            vec![outcome("a", 0.0, Some(0.05), 1, 2, true)],
        );
        close(outcome_probability(&t, "a").unwrap(), 0.05);
        close(expected_outcome_quantity(&t, "a").unwrap(), 0.075);
        close(
            probability_outcome_in_attempts(&t, "a", 20).unwrap(),
            0.6415140775916266,
        );
        close(probability_outcome_in_attempts(&t, "a", 0).unwrap(), 0.0);
    }

    #[test]
    fn multiple_replacement_exact_values() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: true,
            },
            vec![
                outcome("a", 1.0, None, 2, 4, true),
                outcome("b", 1.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&t, "a").unwrap(), 0.75);
        close(expected_outcome_quantity(&t, "a").unwrap(), 3.0);
    }

    #[test]
    fn multiple_no_replacement_symmetric_inclusion() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 2, 4, true),
                outcome("b", 1.0, None, 1, 1, true),
                outcome("c", 1.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&t, "a").unwrap(), 2.0 / 3.0);
        close(expected_outcome_quantity(&t, "a").unwrap(), 2.0);
    }

    #[test]
    fn multiple_no_replacement_single_draw_matches_weights() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 1 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 2.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&t, "a").unwrap(), 1.0 / 3.0);
    }

    #[test]
    fn disabled_outcome_has_zero_probability_and_quantity() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 3.0, None, 1, 1, false),
            ],
        );
        close(outcome_probability(&t, "b").unwrap(), 0.0);
        close(expected_outcome_quantity(&t, "b").unwrap(), 0.0);
        close(outcome_probability(&t, "a").unwrap(), 1.0);
    }

    #[test]
    fn unknown_outcome_is_rejected() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, None, 1, 1, true)],
        );
        assert!(matches!(
            outcome_probability(&t, "nope"),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn replacement_range_averaging() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 2 },
                replacement: true,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 1.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&t, "a").unwrap(), 0.625);
        close(expected_outcome_quantity(&t, "a").unwrap(), 0.75);
    }

    #[test]
    fn no_replacement_asymmetric_inclusion_and_full_draw() {
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 2.0, None, 1, 1, true),
                outcome("c", 3.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&t, "a").unwrap(), 5.0 / 12.0);

        let full = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 3, max: 3 },
                replacement: false,
            },
            vec![
                outcome("a", 1.0, None, 1, 1, true),
                outcome("b", 2.0, None, 1, 1, true),
                outcome("c", 3.0, None, 1, 1, true),
            ],
        );
        close(outcome_probability(&full, "a").unwrap(), 1.0);
    }

    #[test]
    fn inclusion_beyond_twenty_with_small_draws_and_state_cap() {
        let mut outcomes = vec![outcome("target", 1.0, None, 1, 1, true)];
        for i in 0..21 {
            outcomes.push(outcome(&format!("o{i}"), 1.0, None, 1, 1, true));
        }
        let small_draws = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 1 },
                replacement: false,
            },
            outcomes.clone(),
        );
        close(
            outcome_probability(&small_draws, "target").unwrap(),
            1.0 / 22.0,
        );

        let mut outcomes = vec![outcome("target", 1.0, None, 1, 1, true)];
        for i in 0..30 {
            outcomes.push(outcome(&format!("o{i}"), 1.0, None, 1, 1, true));
        }
        let wide_draws = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 20 },
                replacement: false,
            },
            outcomes,
        );
        assert!(matches!(
            outcome_probability(&wide_draws, "target"),
            Err(CoreError::Unsupported(_))
        ));
    }

    #[test]
    fn item_multiple_mechanics_and_attempt_quantities() {
        let gem = |id: &str, weight: f64, qty: u32| Outcome {
            id: id.to_string(),
            item_id: "gem".to_string(),
            weight,
            probability: None,
            quantity: QuantityRange { min: qty, max: qty },
            enabled: true,
        };
        let t = RewardTable {
            id: "t".to_string(),
            name: "T".to_string(),
            selection: SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 2, max: 2 },
                replacement: true,
            },
            outcomes: vec![
                gem("a", 1.0, 2),
                gem("b", 1.0, 4),
                Outcome {
                    id: "c".to_string(),
                    item_id: "rock".to_string(),
                    weight: 2.0,
                    probability: None,
                    quantity: QuantityRange { min: 1, max: 1 },
                    enabled: true,
                },
            ],
        };
        close(item_probability(&t, "gem").unwrap(), 0.75);
        close(expected_item_quantity(&t, "gem").unwrap(), 3.0);
        close(
            expected_item_quantity_in_attempts(&t, "gem", 4).unwrap(),
            12.0,
        );
        close(
            expected_outcome_quantity_in_attempts(&t, "a", 4).unwrap(),
            4.0,
        );
    }

    #[test]
    fn exact_entry_rejects_invalid_table() {
        let t = table(
            SelectionConfig::WeightedSingle,
            vec![outcome("a", 1.0, Some(0.5), 1, 1, true)],
        );
        assert!(matches!(
            outcome_probability(&t, "a"),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn item_level_aggregates() {
        let weighted = RewardTable {
            id: "t".to_string(),
            name: "T".to_string(),
            selection: SelectionConfig::WeightedSingle,
            outcomes: vec![
                Outcome {
                    id: "a".to_string(),
                    item_id: "gem".to_string(),
                    weight: 1.0,
                    probability: None,
                    quantity: QuantityRange { min: 2, max: 2 },
                    enabled: true,
                },
                Outcome {
                    id: "b".to_string(),
                    item_id: "gem".to_string(),
                    weight: 1.0,
                    probability: None,
                    quantity: QuantityRange { min: 4, max: 4 },
                    enabled: true,
                },
                Outcome {
                    id: "c".to_string(),
                    item_id: "rock".to_string(),
                    weight: 2.0,
                    probability: None,
                    quantity: QuantityRange { min: 1, max: 1 },
                    enabled: true,
                },
                Outcome {
                    id: "d".to_string(),
                    item_id: "disabled-gem".to_string(),
                    weight: 5.0,
                    probability: None,
                    quantity: QuantityRange { min: 1, max: 1 },
                    enabled: false,
                },
            ],
        };
        close(item_probability(&weighted, "gem").unwrap(), 0.5);
        close(expected_item_quantity(&weighted, "gem").unwrap(), 1.5);
        assert!(matches!(
            item_probability(&weighted, "absent"),
            Err(CoreError::Validation(_))
        ));
        close(item_probability(&weighted, "disabled-gem").unwrap(), 0.0);

        let independent = table(
            SelectionConfig::IndependentRolls,
            vec![
                outcome("a", 0.0, Some(0.5), 1, 1, true),
                outcome("b", 0.0, Some(0.5), 1, 1, true),
            ],
        );
        let independent = RewardTable {
            outcomes: independent
                .outcomes
                .iter()
                .map(|o| Outcome {
                    item_id: "gem".to_string(),
                    ..o.clone()
                })
                .collect(),
            ..independent
        };
        close(item_probability(&independent, "gem").unwrap(), 0.75);
        close(
            probability_item_in_attempts(&independent, "gem", 2).unwrap(),
            0.9375,
        );
    }
}
