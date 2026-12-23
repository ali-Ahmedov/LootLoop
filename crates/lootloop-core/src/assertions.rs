use crate::error::{CoreError, Result};
use crate::exact::{
    expected_item_quantity, expected_outcome_quantity, item_probability, outcome_probability,
    probability_item_in_attempts, probability_outcome_in_attempts,
};
use crate::model::RewardTable;
use crate::selection::validate_attempt_inputs;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Outcome,
    Item,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssertionTarget {
    pub kind: TargetKind,
    pub id: String,
}

impl AssertionTarget {
    pub fn outcome(id: impl Into<String>) -> Self {
        Self {
            kind: TargetKind::Outcome,
            id: id.into(),
        }
    }

    pub fn item(id: impl Into<String>) -> Self {
        Self {
            kind: TargetKind::Item,
            id: id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Assertion {
    ProbabilityRange {
        target: AssertionTarget,
        min: f64,
        max: f64,
    },
    ExpectedQuantityRange {
        target: AssertionTarget,
        min: f64,
        max: f64,
    },
    ProbabilityWithinAttempts {
        target: AssertionTarget,
        attempts: u64,
        min: f64,
        max: f64,
    },
    MaxProbability {
        target: AssertionTarget,
        max: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssertionStatus {
    Pass,
    Fail,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssertionResult {
    pub status: AssertionStatus,
    pub actual: Option<f64>,
    pub expected: String,
    pub expected_min: Option<f64>,
    pub expected_max: Option<f64>,
    pub message: String,
}

fn validate_bounds(min: f64, max: f64, label: &str, probability: bool) -> Result<()> {
    let invalid = !min.is_finite()
        || !max.is_finite()
        || min < 0.0
        || min > max
        || (probability && max > 1.0);
    if invalid {
        return Err(CoreError::Validation(format!(
            "invalid {label} range {min}..={max}"
        )));
    }
    Ok(())
}

fn validate_probability_bounds(min: f64, max: f64) -> Result<()> {
    validate_bounds(min, max, "probability", true)
}

fn validate_quantity_bounds(min: f64, max: f64) -> Result<()> {
    validate_bounds(min, max, "expected quantity", false)
}

fn in_range(value: f64, min: f64, max: f64) -> bool {
    value >= min && value <= max
}

fn target_probability(table: &RewardTable, target: &AssertionTarget) -> Result<f64> {
    match target.kind {
        TargetKind::Outcome => outcome_probability(table, &target.id),
        TargetKind::Item => item_probability(table, &target.id),
    }
}

fn target_expected_quantity(table: &RewardTable, target: &AssertionTarget) -> Result<f64> {
    match target.kind {
        TargetKind::Outcome => expected_outcome_quantity(table, &target.id),
        TargetKind::Item => expected_item_quantity(table, &target.id),
    }
}

fn target_probability_in_attempts(
    table: &RewardTable,
    target: &AssertionTarget,
    attempts: u64,
) -> Result<f64> {
    match target.kind {
        TargetKind::Outcome => probability_outcome_in_attempts(table, &target.id, attempts),
        TargetKind::Item => probability_item_in_attempts(table, &target.id, attempts),
    }
}

fn finish_evaluation(
    actual: Result<f64>,
    expected: String,
    expected_min: Option<f64>,
    expected_max: Option<f64>,
    predicate: impl Fn(f64) -> bool,
) -> Result<AssertionResult> {
    match actual {
        Ok(value) => {
            let status = if predicate(value) {
                AssertionStatus::Pass
            } else {
                AssertionStatus::Fail
            };
            let verdict = match status {
                AssertionStatus::Pass => "pass",
                _ => "fail",
            };
            Ok(AssertionResult {
                status,
                actual: Some(value),
                expected: expected.clone(),
                expected_min,
                expected_max,
                message: format!("{verdict}: actual {value} vs expected {expected}"),
            })
        }
        Err(CoreError::Unsupported(message)) => Ok(AssertionResult {
            status: AssertionStatus::Unsupported,
            actual: None,
            expected,
            expected_min,
            expected_max,
            message,
        }),
        Err(error) => Err(error),
    }
}

pub fn evaluate(table: &RewardTable, assertion: &Assertion) -> Result<AssertionResult> {
    validate_attempt_inputs(table)?;
    match assertion {
        Assertion::ProbabilityRange { target, min, max } => {
            validate_probability_bounds(*min, *max)?;
            let expected = format!("{min}..={max}");
            finish_evaluation(
                target_probability(table, target),
                expected,
                Some(*min),
                Some(*max),
                |v| in_range(v, *min, *max),
            )
        }
        Assertion::ExpectedQuantityRange { target, min, max } => {
            validate_quantity_bounds(*min, *max)?;
            let expected = format!("{min}..={max}");
            finish_evaluation(
                target_expected_quantity(table, target),
                expected,
                Some(*min),
                Some(*max),
                |v| in_range(v, *min, *max),
            )
        }
        Assertion::ProbabilityWithinAttempts {
            target,
            attempts,
            min,
            max,
        } => {
            validate_probability_bounds(*min, *max)?;
            if *attempts == 0 {
                return Err(CoreError::Validation(
                    "attempts must be at least 1".to_string(),
                ));
            }
            let expected = format!("{min}..={max} within {attempts} attempts");
            finish_evaluation(
                target_probability_in_attempts(table, target, *attempts),
                expected,
                Some(*min),
                Some(*max),
                |v| in_range(v, *min, *max),
            )
        }
        Assertion::MaxProbability { target, max } => {
            validate_probability_bounds(0.0, *max)?;
            let expected = format!("<={max}");
            finish_evaluation(
                target_probability(table, target),
                expected,
                None,
                Some(*max),
                |v| v <= *max,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SelectionConfig;
    use crate::test_support::{outcome, table};

    fn weighted() -> RewardTable {
        table(
            SelectionConfig::WeightedSingle,
            vec![
                outcome("a", 1.0, None, 2, 4, true),
                outcome("b", 3.0, None, 1, 1, true),
            ],
        )
    }

    #[test]
    fn probability_range_pass_and_fail() {
        let t = weighted();
        let pass = Assertion::ProbabilityRange {
            target: AssertionTarget::outcome("a"),
            min: 0.2,
            max: 0.3,
        };
        let result = evaluate(&t, &pass).unwrap();
        assert_eq!(result.status, AssertionStatus::Pass);
        assert_eq!(result.actual, Some(0.25));

        let fail = Assertion::ProbabilityRange {
            target: AssertionTarget::outcome("a"),
            min: 0.3,
            max: 0.4,
        };
        let result = evaluate(&t, &fail).unwrap();
        assert_eq!(result.status, AssertionStatus::Fail);
        assert_eq!(result.actual, Some(0.25));
    }

    #[test]
    fn expected_quantity_range_and_item_target() {
        let t = weighted();
        let assertion = Assertion::ExpectedQuantityRange {
            target: AssertionTarget::outcome("a"),
            min: 0.5,
            max: 1.0,
        };
        let result = evaluate(&t, &assertion).unwrap();
        assert_eq!(result.status, AssertionStatus::Pass);
        assert_eq!(result.actual, Some(0.75));

        let item_quantity = Assertion::ExpectedQuantityRange {
            target: AssertionTarget::item("item-a"),
            min: 0.5,
            max: 1.0,
        };
        let result = evaluate(&t, &item_quantity).unwrap();
        assert_eq!(result.status, AssertionStatus::Pass);
        assert_eq!(result.actual, Some(0.75));

        let item_probability = Assertion::ProbabilityRange {
            target: AssertionTarget::item("item-a"),
            min: 0.2,
            max: 0.3,
        };
        let result = evaluate(&t, &item_probability).unwrap();
        assert_eq!(result.status, AssertionStatus::Pass);
        assert_eq!(result.actual, Some(0.25));

        let item_within = Assertion::ProbabilityWithinAttempts {
            target: AssertionTarget::item("item-a"),
            attempts: 2,
            min: 0.4,
            max: 0.5,
        };
        let result = evaluate(&t, &item_within).unwrap();
        assert_eq!(result.status, AssertionStatus::Pass);
        assert_eq!(result.actual, Some(0.4375));
    }

    #[test]
    fn within_attempts_uses_exact_anchor() {
        let t = table(
            SelectionConfig::IndependentRolls,
            vec![outcome("a", 0.0, Some(0.05), 1, 1, true)],
        );
        let assertion = Assertion::ProbabilityWithinAttempts {
            target: AssertionTarget::outcome("a"),
            attempts: 20,
            min: 0.6,
            max: 0.7,
        };
        let result = evaluate(&t, &assertion).unwrap();
        assert_eq!(result.status, AssertionStatus::Pass);
        let actual = result.actual.unwrap();
        assert!((actual - 0.6415140775916266).abs() < 1e-12);
    }

    #[test]
    fn max_probability_is_inclusive() {
        let t = weighted();
        let too_high = Assertion::MaxProbability {
            target: AssertionTarget::outcome("a"),
            max: 0.2,
        };
        assert_eq!(
            evaluate(&t, &too_high).unwrap().status,
            AssertionStatus::Fail
        );
        let at_limit = Assertion::MaxProbability {
            target: AssertionTarget::outcome("a"),
            max: 0.25,
        };
        assert_eq!(
            evaluate(&t, &at_limit).unwrap().status,
            AssertionStatus::Pass
        );
    }

    #[test]
    fn unsupported_exact_case_reports_unsupported_not_error() {
        let mut outcomes = vec![outcome("target", 1.0, None, 1, 1, true)];
        for i in 0..30 {
            outcomes.push(outcome(&format!("o{i}"), 1.0, None, 1, 1, true));
        }
        let t = table(
            SelectionConfig::MultipleWeighted {
                draws: crate::model::QuantityRange { min: 1, max: 20 },
                replacement: false,
            },
            outcomes,
        );
        let assertion = Assertion::ProbabilityRange {
            target: AssertionTarget::outcome("target"),
            min: 0.0,
            max: 1.0,
        };
        let result = evaluate(&t, &assertion).unwrap();
        assert_eq!(result.status, AssertionStatus::Unsupported);
        assert_eq!(result.actual, None);
    }

    #[test]
    fn invalid_assertion_bounds_are_rejected() {
        let t = weighted();
        let inverted = Assertion::ProbabilityRange {
            target: AssertionTarget::outcome("a"),
            min: 0.4,
            max: 0.3,
        };
        assert!(matches!(
            evaluate(&t, &inverted),
            Err(CoreError::Validation(_))
        ));
        let over_one = Assertion::MaxProbability {
            target: AssertionTarget::outcome("a"),
            max: 1.5,
        };
        assert!(evaluate(&t, &over_one).is_err());
        let zero_attempts = Assertion::ProbabilityWithinAttempts {
            target: AssertionTarget::outcome("a"),
            attempts: 0,
            min: 0.0,
            max: 1.0,
        };
        assert!(evaluate(&t, &zero_attempts).is_err());
    }

    #[test]
    fn all_assertion_variants_and_results_round_trip() {
        let variants = [
            Assertion::ExpectedQuantityRange {
                target: AssertionTarget::item("gem"),
                min: 0.5,
                max: 1.0,
            },
            Assertion::ProbabilityWithinAttempts {
                target: AssertionTarget::outcome("a"),
                attempts: 20,
                min: 0.6,
                max: 0.7,
            },
            Assertion::MaxProbability {
                target: AssertionTarget::item("gem"),
                max: 0.4,
            },
        ];
        for assertion in &variants {
            let json = serde_json::to_string(assertion).unwrap();
            let back: Assertion = serde_json::from_str(&json).unwrap();
            assert_eq!(&back, assertion);
        }
        let item_json = serde_json::to_string(&variants[0]).unwrap();
        assert!(item_json.contains("\"kind\":\"expected_quantity_range\""));
        assert!(item_json.contains("\"target\":{\"kind\":\"item\",\"id\":\"gem\"}"));

        let t = weighted();
        let pass = evaluate(
            &t,
            &Assertion::MaxProbability {
                target: AssertionTarget::outcome("a"),
                max: 0.3,
            },
        )
        .unwrap();
        let pass_json = serde_json::to_string(&pass).unwrap();
        assert!(pass_json.contains("\"status\":\"pass\""));
        assert!(pass_json.contains("\"expected_min\":null"));
        let pass_back: AssertionResult = serde_json::from_str(&pass_json).unwrap();
        assert_eq!(pass_back, pass);
    }

    #[test]
    fn assertion_wire_format_is_pinned() {
        let assertion = Assertion::ProbabilityRange {
            target: AssertionTarget::outcome("a"),
            min: 0.2,
            max: 0.3,
        };
        let json = serde_json::to_string(&assertion).unwrap();
        assert!(json.contains("\"kind\":\"probability_range\""));
        assert!(json.contains("\"target\":{\"kind\":\"outcome\",\"id\":\"a\"}"));
        let back: Assertion = serde_json::from_str(&json).unwrap();
        assert_eq!(back, assertion);
    }
}
