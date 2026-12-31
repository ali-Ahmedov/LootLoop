pub mod agent;
pub mod comparison;
pub mod contract;
pub mod error;
pub mod model_v2;
pub mod simulation;
pub mod version;

pub use comparison::{
    CompareApiRequest, CompareApiResponse, compare_configurations, evaluate_assertions,
};
pub use contract::{ApiEnvelope, ContractPing};
pub use error::{ApiError, ApiErrorCode};
pub use lootloop_core::{
    ActivityStep, Assertion, AssertionComparison, AssertionOutcome, AssertionResult,
    AssertionTarget, AttemptOutcome, CategoryV2, Comparison, ComparisonResult, CurveDef,
    CurvePoint, DiceRoll, DiceSpec, Effect, EvalContext, FormulaError, FormulaOrValue,
    GrantQuantity, ItemPropertyValue, ItemV2, KeepDef, KeepMode, OutcomeDef, ProfileDef, ProjectV2,
    RepeatedRuns, RunResult, ScenarioDef, SourceDef, SourceKind, StateUpdate, StopCondition,
    SweepRow, SweepSpec, UpdateTrigger, VarKind, VarRole, VariableDef, attempt_source,
    attempts_to_first, check_mean, check_percentile, check_statistic, curves_map,
    evaluate_item_property, exact_expected_attempts_chance, exact_expected_roll_value,
    exact_source_success_probability, exact_success_probability, exact_table_expected_quantity,
    exact_table_item_probability, is_valid_identifier, merged_inputs, percentile, roll_chance,
    roll_decimal_range, roll_dice, roll_integer_range, run_activity_sequence, run_repeated,
    run_scenario, run_scenario_cancellable_partial, run_scenario_cancellable_partial_with_entities,
    run_scenario_with_entities, run_sweep, run_sweep_with_entities, sample_mean, stddev,
    stderr_mean, validate_effect_targets, validate_sources,
};
pub use model_v2::{
    classify_project, explain_variable, migrate_v1_json, migrate_v1_json_with_report,
    migrate_v1_project, migrate_v1_project_with_report, pareto_frontier, parse_project_v2,
    project_entity_instances, rare_event_estimate, run_preset_assertions, run_until_stable,
    scenario_report, scenario_report_cancellable, scenario_report_multi,
    scenario_report_multi_cancellable, solve_for_target, validate_project_v2,
};
pub use simulation::{
    ExactItemSummary, ExactOutcomeSummary, ExactSummary, SimulationApiRequest, SimulationResult,
    exact_summary, project_from_value, run_simulation,
};
pub use version::{
    CURRENT_SCHEMA_VERSION, MAX_SUPPORTED_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn reexported_engine_surface_works() {
        let mut spec = DiceSpec::new(1, 20, 3);
        spec.target = Some(15);
        let p = exact_success_probability(&spec).unwrap();
        assert!((p - 0.45).abs() < 1e-12, "p {p}");

        let ctx = EvalContext::new(
            vec![
                VariableDef::input(
                    "base_price",
                    VarKind::Number,
                    lootloop_core::FormulaValue::Num(250.0),
                ),
                VariableDef::derived("sell_value", VarKind::Number, "round(base_price * 1.5)"),
            ],
            HashMap::new(),
            HashMap::new(),
        );
        assert_eq!(
            ctx.resolve("sell_value").unwrap(),
            lootloop_core::FormulaValue::Num(375.0)
        );
    }
}
