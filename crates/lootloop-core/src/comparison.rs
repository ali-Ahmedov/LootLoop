use crate::assertions::{Assertion, AssertionResult, AssertionStatus, evaluate};
use crate::error::{CoreError, Result};
use crate::exact::{
    expected_item_quantity, expected_outcome_quantity, item_probability, outcome_probability,
};
use crate::model::RewardTable;
use crate::selection::validate_attempt_inputs;
use serde::{Deserialize, Serialize};

const PROBABILITY_EPSILON: f64 = 1e-12;
const QUANTITY_EPSILON: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutcomeComparison {
    pub outcome_id: String,
    pub in_baseline: bool,
    pub in_candidate: bool,
    pub baseline_probability: Option<f64>,
    pub candidate_probability: Option<f64>,
    pub probability_delta: Option<f64>,
    pub baseline_expected_quantity: Option<f64>,
    pub candidate_expected_quantity: Option<f64>,
    pub expected_quantity_delta: Option<f64>,
    pub changed: bool,
    pub unsupported: bool,
    pub comparable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemComparison {
    pub item_id: String,
    pub in_baseline: bool,
    pub in_candidate: bool,
    pub baseline_probability: Option<f64>,
    pub candidate_probability: Option<f64>,
    pub probability_delta: Option<f64>,
    pub baseline_expected_quantity: Option<f64>,
    pub candidate_expected_quantity: Option<f64>,
    pub expected_quantity_delta: Option<f64>,
    pub changed: bool,
    pub unsupported: bool,
    pub comparable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonResult {
    pub outcomes: Vec<OutcomeComparison>,
    pub items: Vec<ItemComparison>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssertionComparison {
    pub assertion: Assertion,
    pub baseline: AssertionResult,
    pub candidate: AssertionResult,
    pub regressed: bool,
    pub improved: bool,
    pub became_unsupported: bool,
    pub became_supported: bool,
}

fn delta(baseline: Option<f64>, candidate: Option<f64>) -> Option<f64> {
    match (baseline, candidate) {
        (Some(b), Some(c)) => Some(c - b),
        _ => None,
    }
}

fn is_changed(
    in_baseline: bool,
    in_candidate: bool,
    probability_delta: Option<f64>,
    quantity_delta: Option<f64>,
) -> bool {
    in_baseline != in_candidate
        || probability_delta.is_some_and(|d| d.abs() > PROBABILITY_EPSILON)
        || quantity_delta.is_some_and(|d| d.abs() > QUANTITY_EPSILON)
}

enum SideValue {
    Value(f64),
    Absent,
    Unsupported,
}

fn side_value(result: Result<f64>) -> Result<SideValue> {
    match result {
        Ok(value) => Ok(SideValue::Value(value)),
        Err(CoreError::Unsupported(_)) => Ok(SideValue::Unsupported),
        Err(error) => Err(error),
    }
}

fn option_of(side: &SideValue) -> Option<f64> {
    match side {
        SideValue::Value(value) => Some(*value),
        SideValue::Absent | SideValue::Unsupported => None,
    }
}

fn is_unsupported(sides: &[&SideValue]) -> bool {
    sides.iter().any(|s| matches!(s, SideValue::Unsupported))
}

fn union_ids(baseline_ids: Vec<String>, candidate_ids: Vec<String>) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for id in baseline_ids.into_iter().chain(candidate_ids) {
        if !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    ordered
}

pub fn compare_tables(baseline: &RewardTable, candidate: &RewardTable) -> Result<ComparisonResult> {
    validate_attempt_inputs(baseline)?;
    validate_attempt_inputs(candidate)?;

    let outcome_ids = union_ids(
        baseline.outcomes.iter().map(|o| o.id.clone()).collect(),
        candidate.outcomes.iter().map(|o| o.id.clone()).collect(),
    );
    let mut outcomes = Vec::new();
    for outcome_id in outcome_ids {
        let in_baseline = baseline
            .outcomes
            .iter()
            .any(|o| o.enabled && o.id == outcome_id);
        let in_candidate = candidate
            .outcomes
            .iter()
            .any(|o| o.enabled && o.id == outcome_id);
        let baseline_probability_side = if in_baseline {
            side_value(outcome_probability(baseline, &outcome_id))?
        } else {
            SideValue::Absent
        };
        let candidate_probability_side = if in_candidate {
            side_value(outcome_probability(candidate, &outcome_id))?
        } else {
            SideValue::Absent
        };
        let baseline_expected_side = if in_baseline {
            side_value(expected_outcome_quantity(baseline, &outcome_id))?
        } else {
            SideValue::Absent
        };
        let candidate_expected_side = if in_candidate {
            side_value(expected_outcome_quantity(candidate, &outcome_id))?
        } else {
            SideValue::Absent
        };
        let baseline_probability = option_of(&baseline_probability_side);
        let candidate_probability = option_of(&candidate_probability_side);
        let baseline_expected = option_of(&baseline_expected_side);
        let candidate_expected = option_of(&candidate_expected_side);
        let probability_delta = delta(baseline_probability, candidate_probability);
        let expected_quantity_delta = delta(baseline_expected, candidate_expected);
        outcomes.push(OutcomeComparison {
            changed: is_changed(
                in_baseline,
                in_candidate,
                probability_delta,
                expected_quantity_delta,
            ),
            unsupported: is_unsupported(&[
                &baseline_probability_side,
                &candidate_probability_side,
                &baseline_expected_side,
                &candidate_expected_side,
            ]),
            comparable: probability_delta.is_some() && expected_quantity_delta.is_some(),
            outcome_id,
            in_baseline,
            in_candidate,
            baseline_probability,
            candidate_probability,
            probability_delta,
            baseline_expected_quantity: baseline_expected,
            candidate_expected_quantity: candidate_expected,
            expected_quantity_delta,
        });
    }

    let item_ids = union_ids(
        baseline
            .outcomes
            .iter()
            .map(|o| o.item_id.clone())
            .collect(),
        candidate
            .outcomes
            .iter()
            .map(|o| o.item_id.clone())
            .collect(),
    );
    let mut items = Vec::new();
    for item_id in item_ids {
        let in_baseline = baseline
            .outcomes
            .iter()
            .any(|o| o.enabled && o.item_id == item_id);
        let in_candidate = candidate
            .outcomes
            .iter()
            .any(|o| o.enabled && o.item_id == item_id);
        let baseline_probability_side = if in_baseline {
            side_value(item_probability(baseline, &item_id))?
        } else {
            SideValue::Absent
        };
        let candidate_probability_side = if in_candidate {
            side_value(item_probability(candidate, &item_id))?
        } else {
            SideValue::Absent
        };
        let baseline_expected_side = if in_baseline {
            side_value(expected_item_quantity(baseline, &item_id))?
        } else {
            SideValue::Absent
        };
        let candidate_expected_side = if in_candidate {
            side_value(expected_item_quantity(candidate, &item_id))?
        } else {
            SideValue::Absent
        };
        let baseline_probability = option_of(&baseline_probability_side);
        let candidate_probability = option_of(&candidate_probability_side);
        let baseline_expected = option_of(&baseline_expected_side);
        let candidate_expected = option_of(&candidate_expected_side);
        let probability_delta = delta(baseline_probability, candidate_probability);
        let expected_quantity_delta = delta(baseline_expected, candidate_expected);
        items.push(ItemComparison {
            changed: is_changed(
                in_baseline,
                in_candidate,
                probability_delta,
                expected_quantity_delta,
            ),
            unsupported: is_unsupported(&[
                &baseline_probability_side,
                &candidate_probability_side,
                &baseline_expected_side,
                &candidate_expected_side,
            ]),
            comparable: probability_delta.is_some() && expected_quantity_delta.is_some(),
            item_id,
            in_baseline,
            in_candidate,
            baseline_probability,
            candidate_probability,
            probability_delta,
            baseline_expected_quantity: baseline_expected,
            candidate_expected_quantity: candidate_expected,
            expected_quantity_delta,
        });
    }

    Ok(ComparisonResult { outcomes, items })
}

pub fn compare_assertions(
    baseline: &RewardTable,
    candidate: &RewardTable,
    assertions: &[Assertion],
) -> Result<Vec<AssertionComparison>> {
    validate_attempt_inputs(baseline)?;
    validate_attempt_inputs(candidate)?;
    let mut comparisons = Vec::new();
    for assertion in assertions {
        let baseline_result = evaluate(baseline, assertion)?;
        let candidate_result = evaluate(candidate, assertion)?;
        comparisons.push(AssertionComparison {
            regressed: baseline_result.status == AssertionStatus::Pass
                && candidate_result.status == AssertionStatus::Fail,
            improved: baseline_result.status == AssertionStatus::Fail
                && candidate_result.status == AssertionStatus::Pass,
            became_unsupported: candidate_result.status == AssertionStatus::Unsupported
                && baseline_result.status != AssertionStatus::Unsupported,
            became_supported: baseline_result.status == AssertionStatus::Unsupported
                && candidate_result.status != AssertionStatus::Unsupported,
            assertion: assertion.clone(),
            baseline: baseline_result,
            candidate: candidate_result,
        });
    }
    Ok(comparisons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assertions::{AssertionTarget, TargetKind};
    use crate::model::{QuantityRange, SelectionConfig};
    use crate::test_support::{outcome, table};

    fn weighted(a_weight: f64, b_weight: f64) -> RewardTable {
        table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", a_weight, None, 1, 1, true),
                outcome("b", b_weight, None, 1, 1, true),
            ],
        )
    }

    #[test]
    fn identical_tables_show_no_changes() {
        let t = weighted(1.0, 3.0);
        let result = compare_tables(&t, &t).unwrap();
        assert_eq!(result.outcomes.len(), 2);
        assert!(result.outcomes.iter().all(|o| !o.changed));
        assert!(
            result
                .outcomes
                .iter()
                .all(|o| o.probability_delta == Some(0.0))
        );
        assert!(result.items.iter().all(|i| !i.changed));
    }

    #[test]
    fn weight_change_reports_deltas() {
        let baseline = weighted(1.0, 3.0);
        let candidate = weighted(3.0, 1.0);
        let result = compare_tables(&baseline, &candidate).unwrap();
        let a = result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "a")
            .unwrap();
        assert!(a.changed);
        assert_eq!(a.baseline_probability, Some(0.25));
        assert_eq!(a.candidate_probability, Some(0.75));
        assert_eq!(a.probability_delta, Some(0.5));
    }

    #[test]
    fn added_and_removed_outcomes_are_flagged_by_presence() {
        let baseline = weighted(1.0, 3.0);
        let mut candidate = weighted(1.0, 3.0);
        candidate.outcomes.push(outcome("c", 1.0, None, 1, 1, true));
        candidate.outcomes.retain(|o| o.id != "b");
        let result = compare_tables(&baseline, &candidate).unwrap();
        let b = result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "b")
            .unwrap();
        assert!(b.changed);
        assert!(b.in_baseline && !b.in_candidate);
        assert_eq!(b.candidate_probability, None);
        assert_eq!(b.probability_delta, None);
        let c = result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "c")
            .unwrap();
        assert!(c.changed);
        assert!(!c.in_baseline && c.in_candidate);
        assert_eq!(c.baseline_probability, None);
    }

    #[test]
    fn assertion_regression_and_improvement_are_detected() {
        let baseline = weighted(1.0, 3.0);
        let candidate = weighted(3.0, 1.0);
        let assertions = vec![Assertion::ProbabilityRange {
            target: AssertionTarget {
                kind: TargetKind::Outcome,
                id: "a".to_string(),
            },
            min: 0.2,
            max: 0.3,
        }];
        let forward = compare_assertions(&baseline, &candidate, &assertions).unwrap();
        assert!(forward[0].regressed);
        assert!(!forward[0].improved);
        let reverse = compare_assertions(&candidate, &baseline, &assertions).unwrap();
        assert!(!reverse[0].regressed);
        assert!(reverse[0].improved);
    }

    #[test]
    fn review_regressions_dedup_disabled_roundtrip_and_invalid() {
        let mut gem_table = weighted(1.0, 1.0);
        for outcome in &mut gem_table.outcomes {
            outcome.item_id = "gem".to_string();
        }
        let gem_result = compare_tables(&gem_table, &gem_table).unwrap();
        assert_eq!(gem_result.items.len(), 1);
        assert!(gem_table.outcomes.iter().all(|o| o.enabled));

        let mut baseline = weighted(1.0, 3.0);
        baseline.outcomes[1].enabled = false;
        let candidate = weighted(1.0, 3.0);
        let disabled_result = compare_tables(&baseline, &candidate).unwrap();
        let b = disabled_result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "b")
            .unwrap();
        assert!(!b.in_baseline && b.in_candidate);
        assert_eq!(b.baseline_probability, None);
        assert!(b.changed);

        let roundtrip = compare_tables(&candidate, &candidate).unwrap();
        let json = serde_json::to_string(&roundtrip).unwrap();
        let back: ComparisonResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back, roundtrip);

        let assertions = vec![Assertion::ProbabilityRange {
            target: AssertionTarget {
                kind: TargetKind::Outcome,
                id: "a".to_string(),
            },
            min: 0.2,
            max: 0.3,
        }];
        let comparisons = compare_assertions(&candidate, &candidate, &assertions).unwrap();
        let json = serde_json::to_string(&comparisons).unwrap();
        let back: Vec<AssertionComparison> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, comparisons);

        let mut invalid = weighted(1.0, 3.0);
        invalid.outcomes[0].probability = Some(0.5);
        assert!(compare_tables(&candidate, &invalid).is_err());
        assert!(compare_assertions(&invalid, &candidate, &assertions).is_err());
    }

    #[test]
    fn unsupported_transitions_are_classified() {
        let small = table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("target", 1.0, None, 1, 1, true),
                outcome("other", 1.0, None, 1, 1, true),
            ],
        );
        let mut outcomes = vec![outcome("target", 1.0, None, 1, 1, true)];
        for i in 0..30 {
            outcomes.push(outcome(&format!("o{i}"), 1.0, None, 1, 1, true));
        }
        let large = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 20 },
                replacement: false,
            },
            outcomes,
        );
        let assertions = vec![Assertion::ProbabilityRange {
            target: AssertionTarget {
                kind: TargetKind::Outcome,
                id: "target".to_string(),
            },
            min: 0.4,
            max: 0.6,
        }];
        let forward = compare_assertions(&small, &large, &assertions).unwrap();
        assert!(forward[0].became_unsupported);
        assert!(!forward[0].regressed);
        let reverse = compare_assertions(&large, &small, &assertions).unwrap();
        assert!(reverse[0].became_supported);
        assert!(!reverse[0].improved);
    }

    #[test]
    fn unsupported_exact_comparison_is_incomparable_not_changed() {
        let mut outcomes = vec![outcome("target", 1.0, None, 1, 1, true)];
        for i in 0..30 {
            outcomes.push(outcome(&format!("o{i}"), 1.0, None, 1, 1, true));
        }
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: QuantityRange { min: 1, max: 20 },
                replacement: false,
            },
            outcomes,
        );
        let result = compare_tables(&t, &t).unwrap();
        let target = result
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "target")
            .unwrap();
        assert!(target.in_baseline && target.in_candidate);
        assert_eq!(target.baseline_probability, None);
        assert_eq!(target.probability_delta, None);
        assert!(!target.changed);
        assert!(target.unsupported);
        assert!(!target.comparable);
    }
}
